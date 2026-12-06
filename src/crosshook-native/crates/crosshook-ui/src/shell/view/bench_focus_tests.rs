//! The bench probes' focus after a route switch (YAN-3042): a control built for the first time
//! is registered by the frame that draws it, so a single next-frame attempt misses it.

use std::cell::Cell;
use std::rc::Rc;

use crosshook_widgets::focus::FocusId;
use gpui::TestAppContext;

use super::tests::{focused, open, DEFAULTS};
use crate::bench::health::focus_when_drawn;
use crate::shell::route::Route;

const SIZE: (f32, f32) = (1280.0, 900.0);
/// Settings' default control: drawn only once the Settings page is.
const TARGET: &str = "settings.nav.general";
/// Frames the test runs.
const FRAMES: usize = 5;

/// Switches to Settings and, in the same update, asks for its control within `attempts` frames.
fn switch_and_focus(cx: &mut TestAppContext, attempts: u32) -> (Option<bool>, Option<String>) {
    let (view, cx, _) = open(cx, DEFAULTS, SIZE);
    let outcome = Rc::new(Cell::new(None));
    let seen = outcome.clone();
    let shell = view.downgrade();
    cx.update(|window, cx| {
        view.update(cx, |shell, cx| shell.navigate(Route::Settings, window, cx));
        focus_when_drawn(
            shell,
            FocusId::from(TARGET),
            attempts,
            window,
            Box::new(move |focused| seen.set(Some(focused))),
        );
        // As on a real display, the next frame's callbacks run before that frame draws the
        // new route (the test context draws when this update ends).
        window.simulate_next_frame(cx);
    });
    // Each further pass is one frame: its callbacks run, then it draws.
    for _ in 1..FRAMES {
        cx.update(gpui::Window::simulate_next_frame);
        cx.run_until_parked();
    }
    (outcome.get(), focused(&view, cx))
}

#[gpui::test]
fn one_attempt_runs_before_the_new_route_is_drawn(cx: &mut TestAppContext) {
    let (outcome, _) = switch_and_focus(cx, 1);
    assert_eq!(outcome, Some(false), "the control is not registered yet");
}

#[gpui::test]
fn the_probe_focuses_a_control_once_its_route_is_drawn(cx: &mut TestAppContext) {
    let (outcome, focused) = switch_and_focus(cx, 60);
    assert_eq!(outcome, Some(true));
    assert_eq!(focused.as_deref(), Some(TARGET));
}
