//! Test support: records the AccessKit nodes the widgets build, so a test can read a view's
//! accessibility tree.
//!
//! gpui's test platform never activates AccessKit, so `Window::debug_a11y_tree_json` stays empty
//! under `#[gpui::test]`. Instead, with a [`Recorder`] global set, each widget records the node
//! gpui will build for it: its role, and what gpui's own `Element::write_a11y_info` writes
//! (name, state, actions), plus the flags and synthetic children the widget adds. [`tree`] puts
//! them under a window root as an `accesskit::TreeUpdate` for `accesskit_consumer`.

use std::cell::RefCell;

use gpui::{accesskit, App, Element, Global, InteractiveElement as _};

use super::announcer::RegionNodes;
use super::log::LogA11y;
use super::state::NodeFlags;
use crate::focus::FocusId;

/// One recorded node and its synthetic children.
struct Recorded {
    key: String,
    node: accesskit::Node,
    children: Vec<accesskit::Node>,
}

/// Set as a global to record nodes; absent otherwise, and then recording costs one lookup.
#[derive(Default)]
pub(crate) struct Recorder(RefCell<Vec<Recorded>>);

impl Global for Recorder {}

fn push(cx: &App, key: String, node: accesskit::Node, children: Vec<accesskit::Node>) {
    let Some(recorder) = cx.try_global::<Recorder>() else {
        return;
    };
    let mut nodes = recorder.0.borrow_mut();
    let recorded = Recorded {
        key,
        node,
        children,
    };
    // A control drawn again (the next frame) replaces its earlier record.
    match nodes.iter_mut().find(|r| r.key == recorded.key) {
        Some(slot) => *slot = recorded,
        None => nodes.push(recorded),
    }
}

/// Forgets everything recorded, so the next frame shows only what is drawn now.
pub(crate) fn clear(cx: &App) {
    if let Some(recorder) = cx.try_global::<Recorder>() {
        recorder.0.borrow_mut().clear();
    }
}

/// Records a focusable's node.
pub(crate) fn record<E: Element>(id: &FocusId, element: &E, flags: NodeFlags, cx: &App) {
    let Some(role) = element.a11y_role() else {
        return;
    };
    let mut node = accesskit::Node::new(role);
    element.write_a11y_info(&mut node);
    flags.apply(&mut node);
    push(cx, id.as_str().to_owned(), node, Vec::new());
}

/// Records the announcer's two regions.
pub(crate) fn record_regions(polite: &RegionNodes, assertive: &RegionNodes, cx: &App) {
    for (key, region) in [("live.polite", polite), ("live.assertive", assertive)] {
        let mut node = accesskit::Node::new(region.role);
        let mut children = Vec::new();
        region.write(&mut node, |_, child| children.push(child));
        push(cx, key.to_owned(), node, children);
    }
}

/// Records a log view's node and rows.
pub(crate) fn record_log(key: &str, log: &LogA11y, cx: &App) {
    let element = log.clone().apply(gpui::div().id("recorded-log"));
    let mut node = accesskit::Node::new(element.a11y_role().unwrap_or(accesskit::Role::Log));
    element.write_a11y_info(&mut node);
    let mut rows = Vec::new();
    log.write(&mut node, |_, row| rows.push(row));
    push(cx, key.to_owned(), node, rows);
}

/// The recorded nodes as one tree under a `Role::Window` root, in recording order, and each
/// top-level node's key in the same order.
pub(crate) fn tree(cx: &App) -> (accesskit::TreeUpdate, Vec<(String, accesskit::NodeId)>) {
    let root_id = accesskit::NodeId(0);
    let mut next = 1u64;
    let mut nodes = Vec::new();
    let mut keys = Vec::new();
    let mut top = Vec::new();
    let recorded = cx
        .try_global::<Recorder>()
        .map(|r| r.0.borrow())
        .expect("a Recorder global");
    for entry in recorded.iter() {
        let id = accesskit::NodeId(next);
        next += 1;
        let mut node = entry.node.clone();
        let mut child_ids = Vec::new();
        for child in &entry.children {
            let child_id = accesskit::NodeId(next);
            next += 1;
            child_ids.push(child_id);
            nodes.push((child_id, child.clone()));
        }
        node.set_children(child_ids);
        nodes.push((id, node));
        keys.push((entry.key.clone(), id));
        top.push(id);
    }
    let mut root = accesskit::Node::new(accesskit::Role::Window);
    root.set_children(top);
    nodes.push((root_id, root));
    let update = accesskit::TreeUpdate {
        nodes,
        tree: Some(accesskit::Tree::new(root_id)),
        tree_id: accesskit::TreeId::ROOT,
        focus: root_id,
    };
    (update, keys)
}
