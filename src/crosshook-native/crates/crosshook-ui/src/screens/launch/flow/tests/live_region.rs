//! The pipeline's live region in the recorded accessibility tree (YAN-797): the polite
//! announcer region is a `Role::Status` with `Live::Polite`, and its message is the pipeline
//! summary once a launch changes the status.

use crosshook_view_model::launch::LaunchAction;
use crosshook_widgets::a11y::snapshot;
use gpui::accesskit::{Live, Role};
use gpui::VisualTestContext;

use super::open;

/// The polite region's role, live setting and the values of its message children, from a fresh
/// frame.
fn polite_region(cx: &mut VisualTestContext) -> (Role, Option<Live>, Vec<String>) {
    cx.update(|window, cx| {
        snapshot::clear(cx);
        window.refresh();
    });
    cx.run_until_parked();
    let (update, keys) = cx.update(|_, cx| snapshot::tree(cx));
    let id = keys
        .iter()
        .find(|(key, _)| key == "live.polite")
        .map(|(_, id)| *id)
        .expect("the polite region is recorded");
    let node = |id| {
        update
            .nodes
            .iter()
            .find(|(node_id, _)| *node_id == id)
            .map(|(_, node)| node)
            .expect("node in the tree")
    };
    let region = node(id);
    let messages = region
        .children()
        .iter()
        .map(|child| node(*child).value().unwrap_or_default().to_owned())
        .collect();
    (region.role(), region.live(), messages)
}

/// Classic: pipeline.spec.ts › launch pipeline visualization › aria-live region exists for
/// status announcements.
///
/// Classic's hidden `aria-live="polite"` div holds the summary from the first render; the native
/// announcer speaks only when the launch status changes (YAN-2789: a profile load or a redundant
/// redraw stays quiet), so the region starts empty and carries the summary after a launch.
#[gpui::test]
fn the_polite_live_region_carries_the_pipeline_summary_after_a_launch(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(|cx| cx.set_global(snapshot::Recorder::default()));
    let mut o = open(cx);
    let (role, live, messages) = polite_region(o.cx);
    assert_eq!(role, Role::Status);
    assert_eq!(live, Some(Live::Polite));
    assert!(
        messages.is_empty(),
        "loading a profile announces nothing: {messages:?}"
    );

    o.launch(LaunchAction::Game);
    o.cx.executor()
        .advance_clock(std::time::Duration::from_millis(500));
    o.cx.run_until_parked();
    let expected = o.expected_pipeline_announcement();
    let (role, live, messages) = polite_region(o.cx);
    assert_eq!(role, Role::Status);
    assert_eq!(live, Some(Live::Polite));
    assert_eq!(messages, [expected]);
}
