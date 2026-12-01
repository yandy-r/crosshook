//! Reduced-motion suite: the theme option, the gpui setting and unchanged toast timing.
//!
//! Each switch (`ThemeOptions::reduced_motion`, gpui's `set_reduce_motion`) must disable the enter
//! animation on its own. The proof is the shell's `renders` counter: an animation requests a frame
//! per tick, so the counter rises while it runs and a still overlay leaves it stable.
//!
//! The test platform has no frame loop: `run_until_parked` and the executor clock never deliver
//! the next frame. [`pump`] delivers it by hand (`Window::simulate_next_frame`), which runs the
//! callbacks `with_animation` queued through `request_animation_frame`. Its return value is the
//! number of frame requests, the direct measure of "this overlay is animating".

use std::time::Duration;

use gpui::{div, px, AnyElement, IntoElement as _, Styled as _, TestAppContext, WindowHandle};

use super::harness::{self, advance, HarnessOpts, Shell};
use crate::focus::{A11y, Role};
use crate::overlay::{motion, AnchorTarget, MenuItem, ModalId, ModalSpec, ToastSpec};
use crate::theme::{Theme, ThemeOptions};

/// A frame, as the enter animation ticks.
const FRAME: Duration = Duration::from_millis(16);

/// Far beyond any overlay animation or tooltip delay.
const LONG: Duration = Duration::from_secs(1);

fn reduced_theme() -> HarnessOpts {
    HarnessOpts {
        theme: ThemeOptions {
            reduced_motion: true,
            ..ThemeOptions::default()
        },
        ..HarnessOpts::default()
    }
}

/// Advances the clock by `by`, delivers the next frame the way a platform would, and parks.
/// Returns how many frame callbacks were pending: nonzero only while something asked for a frame.
fn pump(window: WindowHandle<Shell>, cx: &mut TestAppContext, by: Duration) -> usize {
    cx.executor().advance_clock(by);
    let requested = window
        .update(cx, |_, window, cx| window.simulate_next_frame(cx))
        .unwrap();
    cx.run_until_parked();
    requested
}

/// Pumps frames for `total` and returns the frame requests seen.
fn pump_for(window: WindowHandle<Shell>, cx: &mut TestAppContext, total: Duration) -> usize {
    let mut requested = 0;
    let mut elapsed = Duration::ZERO;
    while elapsed < total {
        requested += pump(window, cx, FRAME);
        elapsed += FRAME;
    }
    requested
}

/// Asserts that, from now on, a second of frames requests nothing and draws nothing.
fn assert_still(
    window: WindowHandle<Shell>,
    view: &gpui::Entity<Shell>,
    cx: &mut TestAppContext,
    what: &str,
) {
    let parked = renders(view, cx);
    assert_eq!(
        pump_for(window, cx, LONG),
        0,
        "{what}: no animation frame was requested"
    );
    assert_eq!(renders(view, cx), parked, "{what}: nothing redrew");
}

fn renders(view: &gpui::Entity<Shell>, cx: &mut TestAppContext) -> u32 {
    view.read_with(cx, |shell, _| shell.renders.get())
}

fn ok_button(
    ids: &crate::overlay::ModalCx,
    focus: &mut crate::focus::FocusLayer,
    window: &mut gpui::Window,
    cx: &mut gpui::App,
) -> AnyElement {
    ids.focusable(
        "ok",
        A11y::new(Role::Button, "OK"),
        div().w(px(80.)).h(px(30.)),
    )
    .build(focus, window, cx)
    .into_any_element()
}

/// Opens a modal whose content is one `ok` button, and parks once.
fn open_modal(window: WindowHandle<Shell>, cx: &mut TestAppContext) -> ModalId {
    let id = window
        .update(cx, |shell, _, cx| {
            shell
                .overlays
                .open_modal(ModalSpec::new("Motion").initial_focus("ok"), ok_button, cx)
        })
        .unwrap()
        .expect("the stack has room");
    cx.run_until_parked();
    id
}

/// Whether the modal's button drew a rect, so the content is present in the frame.
fn modal_button_drawn(view: &gpui::Entity<Shell>, cx: &mut TestAppContext, id: ModalId) -> bool {
    let rect = harness::rect_of(view, cx, format!("overlay.{}.ok", id.get()));
    rect.is_some_and(|rect| rect.width > 0.0 && rect.height > 0.0)
}

#[gpui::test]
fn the_default_theme_animates_the_enter_and_settles_after_it(cx: &mut TestAppContext) {
    let (window, view) = harness::open(cx, HarnessOpts::default());
    let id = open_modal(window, cx);
    assert!(modal_button_drawn(&view, cx, id), "the content is present");
    let after_open = renders(&view, cx);

    let mut requested = 0;
    for _ in 0..4 {
        requested += pump(window, cx, FRAME);
    }
    assert!(requested > 0, "the 140 ms enter requested animation frames");
    assert!(
        renders(&view, cx) > after_open,
        "each animation frame redrew the shell (renders stayed at {after_open})"
    );

    pump_for(window, cx, Duration::from_millis(200));
    assert_still(window, &view, cx, "after the enter finished");
    let settled = renders(&view, cx);
    advance(cx, LONG);
    assert_eq!(
        renders(&view, cx),
        settled,
        "the clock alone redraws nothing"
    );
}

#[gpui::test]
fn the_theme_option_alone_draws_the_modal_once_without_animation_frames(cx: &mut TestAppContext) {
    let (window, view) = harness::open(cx, reduced_theme());
    assert!(
        cx.update(|cx| !Theme::global(cx).animates() && !cx.reduce_motion()),
        "only the theme switch is on"
    );
    let id = open_modal(window, cx);
    assert!(
        modal_button_drawn(&view, cx, id),
        "the modal content is present on the first parked frame"
    );

    assert_still(window, &view, cx, "reduced motion in the theme");
    let parked = renders(&view, cx);
    advance(cx, LONG);
    assert_eq!(renders(&view, cx), parked, "advance(1s) added no renders");
}

#[gpui::test]
fn gpuis_reduce_motion_alone_draws_the_modal_once_without_animation_frames(
    cx: &mut TestAppContext,
) {
    let (window, view) = harness::open(cx, HarnessOpts::default());
    cx.update(|cx| cx.set_reduce_motion(true));
    assert!(
        cx.update(|cx| Theme::global(cx).animates() && cx.reduce_motion()),
        "only the gpui switch is on"
    );
    let id = open_modal(window, cx);
    assert!(
        modal_button_drawn(&view, cx, id),
        "the modal content is present on the first parked frame"
    );

    assert_still(window, &view, cx, "gpui reduce_motion");
    let parked = renders(&view, cx);
    advance(cx, LONG);
    assert_eq!(renders(&view, cx), parked, "advance(1s) added no renders");
}

#[gpui::test]
fn an_info_toast_still_expires_at_five_seconds_under_reduced_motion(cx: &mut TestAppContext) {
    let (window, view) = harness::open(cx, reduced_theme());
    harness::update(&view, window, cx, |shell, _, cx| {
        shell.overlays.toast(ToastSpec::info("Saved"), cx);
    });
    let visible = |cx: &mut TestAppContext| {
        window
            .update(cx, |shell, _, cx| shell.overlays.visible_toasts(cx))
            .unwrap()
    };
    assert_eq!(visible(cx), 1, "the toast shows at once");

    advance(cx, Duration::from_millis(4900));
    assert_eq!(visible(cx), 1, "still visible at 4.9 s");
    advance(cx, Duration::from_millis(200));
    assert_eq!(visible(cx), 0, "gone at 5.1 s");
}

/// The two ways to turn motion off, each on its own.
#[derive(Clone, Copy, Debug)]
enum Switch {
    Theme,
    Gpui,
}

fn open_with_switch(
    cx: &mut TestAppContext,
    switch: Switch,
) -> (WindowHandle<Shell>, gpui::Entity<Shell>) {
    match switch {
        Switch::Theme => harness::open(cx, reduced_theme()),
        Switch::Gpui => {
            let opened = harness::open(cx, HarnessOpts::default());
            cx.update(|cx| cx.set_reduce_motion(true));
            opened
        }
    }
}

#[gpui::test]
fn a_menu_under_either_switch_requests_no_animation_frames(cx: &mut TestAppContext) {
    for switch in [Switch::Theme, Switch::Gpui] {
        let (window, view) = open_with_switch(cx, switch);
        let anchor = harness::rect_of(&view, cx, "base.card").expect("base.card registered");
        window
            .update(cx, |shell, _, cx| {
                shell.overlays.open_menu(
                    AnchorTarget::Rect(anchor),
                    vec![
                        MenuItem::action("one", "One"),
                        MenuItem::action("two", "Two"),
                    ],
                    |_, _, _| {},
                    cx,
                )
            })
            .unwrap()
            .expect("the stack has room");
        cx.run_until_parked();
        assert_still(window, &view, cx, &format!("a menu ({switch:?})"));
    }
}

#[gpui::test]
fn a_tooltip_under_either_switch_requests_no_animation_frames(cx: &mut TestAppContext) {
    for switch in [Switch::Theme, Switch::Gpui] {
        let (window, view) = open_with_switch(cx, switch);
        harness::keys(window, cx, "tab tab tab tab");
        assert_eq!(harness::focused(&view, cx).as_deref(), Some("base.tip"));
        advance(cx, Duration::from_millis(350));
        let shown = window
            .update(cx, |shell, _, cx| shell.overlays.tooltip_shown(cx))
            .unwrap();
        assert!(shown.is_some(), "the keyboard tooltip is showing");
        assert_still(window, &view, cx, &format!("a tooltip ({switch:?})"));
    }
}

/// The positive controls of the two tests above: with motion allowed, a menu and a tooltip do
/// request frames, so a zero under a switch is not an artefact of the pump.
#[gpui::test]
fn a_menu_animates_when_motion_is_allowed(cx: &mut TestAppContext) {
    let (window, view) = harness::open(cx, HarnessOpts::default());
    let anchor = harness::rect_of(&view, cx, "base.card").expect("base.card registered");
    window
        .update(cx, |shell, _, cx| {
            shell.overlays.open_menu(
                AnchorTarget::Rect(anchor),
                vec![MenuItem::action("one", "One")],
                |_, _, _| {},
                cx,
            )
        })
        .unwrap()
        .expect("the stack has room");
    cx.run_until_parked();
    assert!(
        pump(window, cx, FRAME) > 0,
        "the menu enter requested a frame"
    );
}

#[gpui::test]
fn a_tooltip_animates_when_motion_is_allowed(cx: &mut TestAppContext) {
    let (window, _view) = harness::open(cx, HarnessOpts::default());
    harness::keys(window, cx, "tab tab tab tab");
    advance(cx, Duration::from_millis(350));
    assert!(
        pump(window, cx, FRAME) > 0,
        "the tooltip enter requested a frame"
    );
}

#[gpui::test]
fn the_enter_helper_agrees_with_each_switch(cx: &mut TestAppContext) {
    let animated = Theme::new(ThemeOptions::default());
    let still = Theme::new(ThemeOptions {
        reduced_motion: true,
        ..ThemeOptions::default()
    });
    assert!(cx.update(|cx| motion::enter(&animated, cx)).is_some());
    assert!(cx.update(|cx| motion::enter(&still, cx)).is_none());
    cx.update(|cx| cx.set_reduce_motion(true));
    assert!(cx.update(|cx| motion::enter(&animated, cx)).is_none());
}
