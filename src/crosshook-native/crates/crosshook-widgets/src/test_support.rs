//! Test helpers shared by the crate's `#[gpui::test]` suites that are not tied to one root view.
//!
//! The overlay suites keep their shell-specific helpers next to the shell
//! (`crate::overlay::gpui_tests::harness`). What works on any root view lives here, so a suite
//! with a different shell (a focus-only view, say) pumps frames exactly like the overlay suites.

use std::time::Duration;

use gpui::{Render, TestAppContext, WindowHandle};

/// A frame, as the enter animation ticks.
pub(crate) const FRAME: Duration = Duration::from_millis(16);

/// Advances the clock by `by`, delivers the next frame the way a platform would, and parks.
/// Returns how many frame callbacks were pending: nonzero only while something asked for a frame.
///
/// The test platform has no frame loop: `run_until_parked` and the executor clock never deliver
/// the next frame. This delivers it by hand (`Window::simulate_next_frame`), which runs the
/// callbacks `with_animation` queued through `request_animation_frame`. `V` is the root view.
pub(crate) fn pump<V: Render>(
    window: WindowHandle<V>,
    cx: &mut TestAppContext,
    by: Duration,
) -> usize {
    cx.executor().advance_clock(by);
    let requested = window
        .update(cx, |_, window, cx| window.simulate_next_frame(cx))
        .unwrap();
    cx.run_until_parked();
    requested
}

/// Pumps frames for `total` and returns the frame requests seen.
pub(crate) fn pump_for<V: Render>(
    window: WindowHandle<V>,
    cx: &mut TestAppContext,
    total: Duration,
) -> usize {
    let mut requested = 0;
    let mut elapsed = Duration::ZERO;
    while elapsed < total {
        requested += pump(window, cx, FRAME);
        elapsed += FRAME;
    }
    requested
}
