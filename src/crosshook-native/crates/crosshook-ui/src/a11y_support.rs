//! The one place tests read the recorded accessibility tree (YAN-797). Compiled for unit tests
//! and for the `test-support` feature (integration tests link the lib without `cfg(test)`).

use crosshook_widgets::a11y::{audit, snapshot};
use gpui::{accesskit, App, VisualTestContext};

/// Starts recording the accessibility tree; call before the first frame that should be read.
pub fn record(cx: &mut App) {
    cx.set_global(snapshot::Recorder::default());
}

/// The accessibility tree of a fresh frame and each recorded node's key. Needs [`record`] first.
pub fn fresh_tree(
    cx: &mut VisualTestContext,
) -> (accesskit::TreeUpdate, Vec<(String, accesskit::NodeId)>) {
    cx.update(|window, cx| {
        snapshot::clear(cx);
        window.refresh();
    });
    cx.run_until_parked();
    cx.update(|_, cx| snapshot::tree(cx))
}

/// Audits a fresh frame's tree; `scope` limits it to recorded keys with that prefix.
pub fn audit(cx: &mut VisualTestContext, scope: Option<&str>) -> audit::Report {
    let (update, keys) = fresh_tree(cx);
    audit::audit(&update, &keys, scope)
}

/// The raw node recorded as `key` in `update`, or `None` when it is not drawn.
pub fn node<'a>(
    update: &'a accesskit::TreeUpdate,
    keys: &[(String, accesskit::NodeId)],
    key: &str,
) -> Option<&'a accesskit::Node> {
    let id = keys.iter().find(|(k, _)| k == key)?.1;
    update
        .nodes
        .iter()
        .find(|(node_id, _)| *node_id == id)
        .map(|(_, node)| node)
}
