//! Window-level helpers shared by the core-loop rigs ([`super::Harness`] and the onboarding
//! rig): the observed widgets of the one test window, toasts, and a bounded frame loop.

use std::time::{Duration, Instant};

use crosshook_ui::testing::Simulator;
use gpui::{AppContext as _, ElementId, TestAppContext};
use gpui_kit::test::ElementSnapshot;

/// How long a frame loop waits before failing the test.
const SETTLE_CAP: Duration = Duration::from_secs(10);

/// The snapshots of every observed widget in the one test window that satisfy `keep`.
fn snapshots(
    cx: &mut TestAppContext,
    keep: impl Fn(&ElementSnapshot) -> bool,
) -> Vec<ElementSnapshot> {
    let [window] = cx.windows().try_into().expect("one test window");
    cx.update_window(window, |_, window, _| {
        gpui_base::test_support::snapshots(window)
            .into_iter()
            .filter(|widget| keep(widget))
            .collect()
    })
    .unwrap()
}

/// `(path, id)` of every observed widget whose label satisfies `match_label`, in draw order.
pub fn widgets(
    cx: &mut TestAppContext,
    match_label: impl Fn(&str) -> bool,
) -> Vec<(Vec<ElementId>, ElementId)> {
    snapshots(cx, |widget| widget.label().is_some_and(&match_label))
        .into_iter()
        .filter_map(|widget| {
            let path = widget.path().to_vec();
            let id = path.last().cloned()?;
            Some((path, id))
        })
        .collect()
}

/// The first drawn form or dialog field named `label` (its accessible name) that has a value.
pub fn field(cx: &mut TestAppContext, label: &str) -> Option<ElementSnapshot> {
    snapshots(cx, |widget| {
        widget.label() == Some(label) && widget.value().is_some()
    })
    .into_iter()
    .next()
}

/// Whether a toast is on screen (its Dismiss control is an observed widget; the toast card
/// itself is not).
pub fn toast_shown(cx: &mut TestAppContext) -> bool {
    widgets(cx, |_| true).iter().any(|(path, _)| {
        path.iter()
            .any(|id| format!("{id:?}").starts_with("NamedInteger(\"toast\""))
    })
}

/// Runs foreground work and frames until `done` holds; fails with `failure`'s text after
/// [`SETTLE_CAP`]. Timers do not advance here.
pub fn render_until(
    cx: &mut TestAppContext,
    sim: &Simulator,
    mut done: impl FnMut(&mut TestAppContext) -> bool,
    failure: impl Fn(&mut TestAppContext) -> String,
) {
    let deadline = Instant::now() + SETTLE_CAP;
    loop {
        cx.run_until_parked();
        sim.render(cx);
        if done(cx) {
            return;
        }
        assert!(Instant::now() < deadline, "{}", failure(cx));
        std::thread::sleep(Duration::from_millis(5));
    }
}
