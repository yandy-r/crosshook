//! The pipeline's live region in the recorded accessibility tree (YAN-797): the polite
//! announcer region is a `Role::Status` with `Live::Polite`, and its message is the pipeline
//! summary once a launch changes the status.

use crosshook_view_model::launch::LaunchAction;
use crosshook_widgets::a11y::LiveConfig;
use gpui::accesskit::{Live, Role};
use gpui::VisualTestContext;

use super::open;
use crate::a11y_support::{fresh_tree, node, record};

/// The polite region's role, live setting and the values of its message children, from a fresh
/// frame.
fn polite_region(cx: &mut VisualTestContext) -> (Role, Option<Live>, Vec<String>) {
    let (update, keys) = fresh_tree(cx);
    let region = node(&update, &keys, "live.polite").expect("the polite region is recorded");
    let messages = region
        .children()
        .iter()
        .map(|child| {
            let (_, child) = update
                .nodes
                .iter()
                .find(|(id, _)| id == child)
                .expect("node in the tree");
            child.value().unwrap_or_default().to_owned()
        })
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
    cx.update(record);
    let mut o = open(cx);
    let (role, live, messages) = polite_region(o.cx);
    assert_eq!(role, Role::Status);
    assert_eq!(live, Some(Live::Polite));
    assert!(
        messages.is_empty(),
        "loading a profile announces nothing: {messages:?}"
    );

    o.launch(LaunchAction::Game);
    // The announcer shows a region's first message after its minimum interval.
    o.cx.executor()
        .advance_clock(LiveConfig::default().min_interval);
    o.cx.run_until_parked();
    let expected = o.expected_pipeline_announcement();
    let (role, live, messages) = polite_region(o.cx);
    assert_eq!(role, Role::Status);
    assert_eq!(live, Some(Live::Polite));
    assert_eq!(messages, [expected]);
}
