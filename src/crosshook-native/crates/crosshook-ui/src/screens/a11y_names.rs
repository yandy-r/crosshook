//! Accessible-name helpers shared by the screen tests (YAN-905): read the AccessKit tree of a
//! fresh frame and look controls up by their recorded key (the focus id).

use crosshook_widgets::a11y::snapshot;
use gpui::{accesskit::Role, VisualTestContext};

/// One recorded control: its key (the focus id), role and accessible name.
pub(crate) type Recorded = (String, Role, String);

/// Each recorded control's key, role and name, from a fresh frame.
pub(crate) fn recorded(cx: &mut VisualTestContext) -> Vec<Recorded> {
    cx.update(|window, cx| {
        snapshot::clear(cx);
        window.refresh();
    });
    cx.run_until_parked();
    let (update, keys) = cx.update(|_, cx| snapshot::tree(cx));
    keys.into_iter()
        .filter_map(|(key, id)| {
            let (_, node) = update.nodes.iter().find(|(node_id, _)| *node_id == id)?;
            Some((
                key,
                node.role(),
                node.label().unwrap_or_default().to_owned(),
            ))
        })
        .collect()
}

/// The role and name of the control recorded as `key`; panics when it is not drawn.
pub(crate) fn named(nodes: &[Recorded], key: &str) -> (Role, String) {
    nodes
        .iter()
        .find(|(k, _, _)| k == key)
        .map(|(_, role, name)| (*role, name.clone()))
        .unwrap_or_else(|| panic!("{key} is not drawn: {nodes:?}"))
}

/// Every recorded control under `prefix` has a non-blank name; returns how many there are.
pub(crate) fn assert_all_named(nodes: &[Recorded], prefix: &str) -> usize {
    let scoped: Vec<_> = nodes
        .iter()
        .filter(|(k, _, _)| k.starts_with(prefix))
        .collect();
    for (key, role, name) in &scoped {
        assert!(!name.trim().is_empty(), "{key} ({role:?}) has no name");
    }
    scoped.len()
}

/// Audits a fresh frame's accessibility tree (YAN-797): every interactive node under `scope`
/// has a role and a name, every dialog is named and modal. Needs a `snapshot::Recorder` global.
pub(crate) fn audit(
    cx: &mut VisualTestContext,
    scope: Option<&str>,
) -> crosshook_widgets::a11y::audit::Report {
    cx.update(|window, cx| {
        snapshot::clear(cx);
        window.refresh();
    });
    cx.run_until_parked();
    let (update, keys) = cx.update(|_, cx| snapshot::tree(cx));
    crosshook_widgets::a11y::audit::audit(&update, &keys, scope)
}
