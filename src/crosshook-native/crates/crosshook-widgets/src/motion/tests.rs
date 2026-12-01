//! Motion presets and the idle guarantee, on a fake clock.
//!
//! Frame requests are counted with [`pump`] (`Window::simulate_next_frame`): an animation asks
//! for a frame per tick, so a nonzero count means "animating" and zero means the window is idle.
//! The three preference modes reach widgets as the theme's `reduced_motion` and gpui's
//! `reduce_motion` (the bridge resolves `auto` from the portal), so each mode is one setting here.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    div, px, AnyElement, Context, IntoElement, ParentElement as _, Render, Styled as _,
    TestAppContext, Window, WindowHandle,
};

use super::{animate, motion_allowed, preset_animation, transition_animation, MotionKind};
use super::{MotionPreset, Transition};
use crate::test_support::pump;
use crate::theme::{Theme, ThemeOptions};

/// What a [`Scene`] draws each frame.
pub(crate) type Draw = Box<dyn Fn(&Theme, &mut Window, &mut gpui::App) -> AnyElement>;

/// A root view that draws one element and counts its renders.
pub(crate) struct Scene {
    pub draw: Draw,
    pub renders: Rc<Cell<u32>>,
}

impl Render for Scene {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.renders.set(self.renders.get() + 1);
        let theme = Theme::global(cx).clone();
        div().size_full().child((self.draw)(&theme, window, cx))
    }
}

/// The user's motion preference, as the shell applies it.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Mode {
    /// `full` (or `auto` with no OS preference): motion allowed.
    On,
    /// `reduced`: the theme's reduced motion.
    Off,
    /// `auto` with the OS asking for reduced motion: the shell sets both switches.
    AutoReduced,
    /// gpui's own `reduce_motion` alone (Kit spinners and `with_animation` follow it).
    GpuiOnly,
}

impl Mode {
    pub(crate) const ALL: [Mode; 4] = [Mode::On, Mode::Off, Mode::AutoReduced, Mode::GpuiOnly];

    fn allows_motion(self) -> bool {
        matches!(self, Mode::On)
    }
}

/// Opens a window drawing `draw` under `mode`; returns it with its render counter.
pub(crate) fn open(
    cx: &mut TestAppContext,
    mode: Mode,
    draw: Draw,
) -> (WindowHandle<Scene>, Rc<Cell<u32>>) {
    let reduced_theme = matches!(mode, Mode::Off | Mode::AutoReduced);
    let reduced_gpui = matches!(mode, Mode::AutoReduced | Mode::GpuiOnly);
    cx.update(|cx| {
        let theme = Theme::new(ThemeOptions {
            reduced_motion: reduced_theme,
            ..ThemeOptions::default()
        });
        Theme::set_global(theme, cx);
        cx.set_reduce_motion(reduced_gpui);
    });
    let renders = Rc::new(Cell::new(0));
    let counter = renders.clone();
    let window = cx.add_window(move |_, _| Scene {
        draw,
        renders: counter,
    });
    cx.run_until_parked();
    (window, renders)
}

/// Frame requests over `seconds` of fake time, one pump per second.
pub(crate) fn frames_over(
    window: WindowHandle<Scene>,
    cx: &mut TestAppContext,
    seconds: u32,
) -> usize {
    (0..seconds)
        .map(|_| pump(window, cx, Duration::from_secs(1)))
        .sum()
}

fn dot(preset: MotionPreset) -> Draw {
    Box::new(move |theme, _, cx| animate(div().size(px(8.)), "dot", preset, theme, cx))
}

#[test]
fn there_is_one_preset_per_classic_keyframes_rule() {
    let names: std::collections::BTreeSet<_> = MotionPreset::ALL
        .iter()
        .map(|p| p.classic_keyframes())
        .collect();
    assert_eq!(names.len(), 9);
    for expected in [
        "crosshook-pulse",
        "crosshook-pulse-waiting",
        "crosshook-launch-optimizations-pulse",
        "crosshook-host-tool-dashboard-pulse",
        "crosshook-skeleton-pulse",
        "crosshook-skeleton-shimmer",
        "crosshook-offline-spin",
        "crosshook-select-in",
        "crosshook-toast-slide-in",
    ] {
        assert!(names.contains(expected), "{expected}");
    }
}

#[test]
fn presets_keep_classic_timing() {
    let theme = Theme::default();
    let ms = |p: MotionPreset| p.duration(&theme).as_millis();
    assert_eq!(ms(MotionPreset::LaunchPulse), 2000);
    assert_eq!(ms(MotionPreset::LaunchPulseWaiting), 2000);
    assert_eq!(ms(MotionPreset::LaunchOptimizationsPulse), 1600);
    assert_eq!(ms(MotionPreset::HostToolPulse), 1400);
    assert_eq!(ms(MotionPreset::SkeletonPulse), 1500);
    assert_eq!(
        ms(MotionPreset::SkeletonShimmer),
        1800,
        "--crosshook-skeleton-duration"
    );
    assert_eq!(ms(MotionPreset::OfflineSpin), 900);
    assert_eq!(ms(MotionPreset::SelectIn), 120);
    assert_eq!(ms(MotionPreset::ToastSlideIn), 200);
    assert_eq!(Transition::Fast.duration(&theme).as_millis(), 140);
    assert_eq!(Transition::Standard.duration(&theme).as_millis(), 220);
    for preset in MotionPreset::ALL {
        let one_shot = matches!(preset.kind(), MotionKind::Enter { .. });
        assert_eq!(preset.repeats(), !one_shot, "{preset:?}");
        if let MotionKind::Pulse { low, high } = preset.kind() {
            assert!((0.0..high).contains(&low) && high <= 1.0, "{preset:?}");
        }
    }
}

#[gpui::test]
fn only_mode_on_builds_animations(cx: &mut TestAppContext) {
    for mode in Mode::ALL {
        let (window, _) = open(cx, mode, Box::new(|_, _, _| div().into_any_element()));
        window
            .update(cx, |_, _, cx| {
                let theme = Theme::global(cx);
                assert_eq!(motion_allowed(theme, cx), mode.allows_motion(), "{mode:?}");
                for preset in MotionPreset::ALL {
                    assert_eq!(
                        preset_animation(preset, theme, cx).is_some(),
                        mode.allows_motion(),
                        "{mode:?} {preset:?}"
                    );
                }
                assert_eq!(
                    transition_animation(Transition::Fast, theme, cx).is_some(),
                    mode.allows_motion(),
                    "{mode:?}"
                );
            })
            .unwrap();
    }
}

#[gpui::test]
fn a_looping_preset_requests_frames_only_when_motion_is_on(cx: &mut TestAppContext) {
    for mode in Mode::ALL {
        let (window, renders) = open(cx, mode, dot(MotionPreset::LaunchPulse));
        let frames = frames_over(window, cx, 3);
        if mode.allows_motion() {
            assert_eq!(frames, 3, "{mode:?}: one request per delivered frame");
        } else {
            let parked = renders.get();
            assert_eq!(frames, 0, "{mode:?}: no animation frame is requested");
            assert_eq!(frames_over(window, cx, 3), 0, "{mode:?}");
            assert_eq!(renders.get(), parked, "{mode:?}: nothing redraws");
        }
    }
}

#[gpui::test]
fn a_one_shot_preset_stops_requesting_frames_when_done(cx: &mut TestAppContext) {
    let (window, _) = open(cx, Mode::On, dot(MotionPreset::ToastSlideIn));
    assert!(
        pump(window, cx, Duration::from_millis(16)) > 0,
        "the enter is running"
    );
    // Well past the 200 ms enter: the finishing frame may still be pending once.
    frames_over(window, cx, 1);
    assert_eq!(frames_over(window, cx, 5), 0, "a finished enter is idle");
}

#[gpui::test]
fn the_spinner_is_static_without_motion(cx: &mut TestAppContext) {
    for mode in Mode::ALL {
        let draw: Draw =
            Box::new(|theme, _, cx| super::spin_svg(gpui::svg().size(px(12.)), "spin", theme, cx));
        let (window, _) = open(cx, mode, draw);
        let frames = frames_over(window, cx, 2);
        assert_eq!(frames > 0, mode.allows_motion(), "{mode:?}");
    }
}

/// The bench idle gate: once the last animation has finished, a window requests no frame and
/// does not redraw for a full minute, whatever the motion mode. The window still draws the
/// animated element, so a preset that kept requesting frames would fail here.
#[gpui::test]
fn after_the_last_animation_a_window_requests_no_frames_for_sixty_seconds(cx: &mut TestAppContext) {
    for mode in Mode::ALL {
        let draw: Draw = Box::new(|theme, _, cx| {
            div()
                .child(animate(
                    div().size(px(8.)),
                    "select",
                    MotionPreset::SelectIn,
                    theme,
                    cx,
                ))
                .child(animate(
                    div().size(px(8.)),
                    "toast",
                    MotionPreset::ToastSlideIn,
                    theme,
                    cx,
                ))
                .into_any_element()
        });
        let (window, renders) = open(cx, mode, draw);
        // Let both enters finish (200 ms at most).
        frames_over(window, cx, 1);
        let parked = renders.get();
        assert_eq!(frames_over(window, cx, 60), 0, "{mode:?}");
        assert_eq!(renders.get(), parked, "{mode:?}: no redraw while idle");
    }
}
