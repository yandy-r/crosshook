//! Reduced motion on the Library (YAN-797): covers that are still loading pulse, unless the
//! user asked for reduced motion, in which case an idle Library requests no animation frames.

use super::*;

/// Art that never arrives: every tile with a cover key stays in its loading placeholder.
struct PendingArt;

impl CoverSource for PendingArt {
    fn load(&self, _: CoverKey) -> LocalFuture<Result<Cover, CoverFailure>> {
        Box::pin(std::future::pending())
    }
}

/// A Library whose covers never finish loading.
fn open_loading(cx: &mut TestAppContext) -> (Entity<Shell>, &mut VisualTestContext) {
    let (mut host, _harness) = shell_host(library_backend(), true);
    host.library.as_mut().expect("library").covers = Rc::new(PendingArt);
    open_host(cx, host)
}

/// Animation frames the window requests in steady state: a fresh frame is drawn and its
/// callbacks drained first, then the next frame's are counted.
fn idle_frames(cx: &mut VisualTestContext) -> usize {
    cx.run_until_parked();
    let mut count = 0;
    for _ in 0..2 {
        count = cx.update(|window, cx| {
            window.refresh();
            let _ = window.draw(cx);
            window.simulate_next_frame(cx)
        });
    }
    count
}

/// The control: with motion allowed, the loading covers pulse and keep requesting frames, so
/// the reduced-motion test below cannot pass by drawing nothing.
#[gpui::test]
fn loading_covers_and_thumbnails_request_animation_frames_when_motion_is_allowed(
    cx: &mut TestAppContext,
) {
    let (view, cx) = open_loading(cx);
    for mode in [LibraryViewMode::Grid, LibraryViewMode::List] {
        send(&view, cx, LibraryIntent::SetViewMode(mode));
        assert!(
            idle_frames(cx) > 0,
            "{mode:?}: the loading placeholders pulse"
        );
    }
}

/// Classic: smoke.spec.ts › reduced-motion smoke › library renders without console errors under
/// prefers-reduced-motion (Classic checks the transition durations collapse; the native
/// equivalent is that nothing animates, so an idle Library requests no frames at all).
#[gpui::test]
fn an_idle_library_requests_no_animation_frames_under_reduced_motion(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    let (view, cx) = open_loading(cx);
    assert_eq!(
        visible(&view, cx),
        ["alpha", "beta", "gamma"],
        "the Library renders its cards"
    );
    for mode in [LibraryViewMode::Grid, LibraryViewMode::List] {
        send(&view, cx, LibraryIntent::SetViewMode(mode));
        assert_eq!(
            idle_frames(cx),
            0,
            "{mode:?}: no animation ticks while idle"
        );
    }
    // Stays idle: the clock moving on wakes nothing.
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(5));
    assert_eq!(idle_frames(cx), 0);
}

/// The theme's own reduced-motion option (Settings) holds the same.
#[gpui::test]
fn the_theme_reduced_motion_option_stops_the_pulse_too(cx: &mut TestAppContext) {
    let (_view, cx) = open_loading(cx);
    cx.update(|window, cx| {
        let options = crosshook_widgets::theme::ThemeOptions {
            reduced_motion: true,
            ..crosshook_widgets::theme::ThemeOptions::default()
        };
        Theme::set_global(Theme::new(options), cx);
        window.refresh();
    });
    assert_eq!(idle_frames(cx), 0);
}
