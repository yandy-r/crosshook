//! Test support: records the AccessKit nodes the widgets build, so a test can read a view's
//! accessibility tree.
//!
//! gpui's test platform never activates AccessKit, so `Window::debug_a11y_tree_json` stays empty
//! under `#[gpui::test]`. Instead, with a [`Recorder`] global set, each widget records the node
//! gpui will build for it: its role, and what gpui's own `Element::write_a11y_info` writes
//! (name, state, actions), plus the flags and synthetic children the widget adds. [`tree`] puts
//! them under a window root as an `accesskit::TreeUpdate` for `accesskit_consumer`.

use std::cell::RefCell;
use std::collections::HashMap;

use gpui::{accesskit, App, Element, Global, InteractiveElement as _};

use super::announcer::RegionNodes;
use super::log::LogA11y;
use super::state::NodeFlags;
use super::TreeInfo;
use crate::focus::FocusId;

/// One recorded node and its synthetic children.
struct Recorded {
    key: String,
    parent: Option<String>,
    node: accesskit::Node,
    children: Vec<accesskit::Node>,
    focused: bool,
}

/// Set as a global to record nodes; absent otherwise, and then recording costs one lookup.
#[derive(Default)]
pub struct Recorder(RefCell<Vec<Recorded>>);

impl Global for Recorder {}

/// Whether a [`Recorder`] is set: the one lookup that lets every `record_*` return before it
/// builds a node.
fn recording(cx: &App) -> bool {
    cx.try_global::<Recorder>().is_some()
}

fn push(
    cx: &App,
    key: String,
    parent: Option<String>,
    node: accesskit::Node,
    children: Vec<accesskit::Node>,
    focused: bool,
) {
    let Some(recorder) = cx.try_global::<Recorder>() else {
        return;
    };
    let mut nodes = recorder.0.borrow_mut();
    let recorded = Recorded {
        key,
        parent,
        node,
        children,
        focused,
    };
    // A control drawn again (the next frame) replaces its earlier record.
    match nodes.iter_mut().find(|r| r.key == recorded.key) {
        Some(slot) => *slot = recorded,
        None => nodes.push(recorded),
    }
}

/// Forgets everything recorded, so the next frame shows only what is drawn now.
pub fn clear(cx: &App) {
    if let Some(recorder) = cx.try_global::<Recorder>() {
        recorder.0.borrow_mut().clear();
    }
}

/// Records a focusable's node.
pub(crate) fn record<E: Element>(
    id: &FocusId,
    element: &E,
    flags: NodeFlags,
    focused: bool,
    cx: &App,
) {
    record_element_with_flags(id.as_str().to_owned(), None, element, flags, focused, cx);
}

/// Records any element with an AccessKit role, optionally beneath another recorded key.
pub fn record_element<E: Element>(
    key: String,
    parent: Option<String>,
    element: &E,
    focused: bool,
    cx: &App,
) {
    record_element_with_flags(key, parent, element, NodeFlags::default(), focused, cx);
}

/// Like [`record_element`], with the disabled flag that gpui keeps outside the element's info.
pub fn record_element_state<E: Element>(
    key: String,
    parent: Option<String>,
    element: &E,
    disabled: bool,
    focused: bool,
    cx: &App,
) {
    let flags = NodeFlags {
        disabled,
        modal: false,
    };
    record_element_with_flags(key, parent, element, flags, focused, cx);
}

pub(crate) fn record_element_with_flags<E: Element>(
    key: String,
    parent: Option<String>,
    element: &E,
    flags: NodeFlags,
    focused: bool,
    cx: &App,
) {
    if !recording(cx) {
        return;
    }
    let Some(role) = element.a11y_role() else {
        return;
    };
    let mut node = accesskit::Node::new(role);
    element.write_a11y_info(&mut node);
    flags.apply(&mut node);
    push(cx, key, parent, node, Vec::new(), focused);
}

/// Records the GPUI Kit input's node. Kit owns the real node; this projection lets the recorder
/// catch a second entry emitted by our wrapper and checks the value and name Kit receives. Kit
/// never marks its node disabled (it has no setter for it), so neither does the projection: a
/// disabled field must not draw Kit's input at all.
pub fn record_text_input(
    id: &FocusId,
    label: &str,
    value: Option<String>,
    focused: bool,
    cx: &App,
) {
    if !recording(cx) {
        return;
    }
    let masked = value.is_none();
    let mut node = accesskit::Node::new(if masked {
        accesskit::Role::PasswordInput
    } else {
        accesskit::Role::TextInput
    });
    node.set_label(label.to_owned());
    if let Some(value) = value {
        node.set_value(value);
    }
    node.add_action(accesskit::Action::Focus);
    push(
        cx,
        format!("{}.kit", id.as_str()),
        None,
        node,
        Vec::new(),
        focused,
    );
}

/// Records the announcer's two regions.
pub(crate) fn record_regions(polite: &RegionNodes, assertive: &RegionNodes, cx: &App) {
    if !recording(cx) {
        return;
    }
    for (key, region) in [("live.polite", polite), ("live.assertive", assertive)] {
        let mut node = accesskit::Node::new(region.role);
        let mut children = Vec::new();
        region.write(&mut node, |_, child| children.push(child));
        push(cx, key.to_owned(), None, node, children, false);
    }
}

/// Records a log view's node and rows.
pub fn record_log(key: &str, log: &LogA11y, cx: &App) {
    if !recording(cx) {
        return;
    }
    let element = log.clone().apply(gpui::div().id("recorded-log"));
    let mut node = accesskit::Node::new(element.a11y_role().unwrap_or(accesskit::Role::Log));
    element.write_a11y_info(&mut node);
    let mut rows = Vec::new();
    log.write(&mut node, |_, row| rows.push(row));
    push(cx, key.to_owned(), None, node, rows, false);
}

/// The recorded nodes as one tree under a `Role::Window` root and each node's key. Nodes with a
/// recorded parent are attached beneath it; all others are top-level, in recording order.
pub fn tree(cx: &App) -> (accesskit::TreeUpdate, Vec<(String, accesskit::NodeId)>) {
    let root_id = accesskit::NodeId(0);
    let mut next = 1u64;
    let recorded = cx
        .try_global::<Recorder>()
        .map(|r| r.0.borrow())
        .expect("a Recorder global");
    let mut ids = HashMap::new();
    let mut keys = Vec::new();
    for entry in recorded.iter() {
        let id = accesskit::NodeId(next);
        next += 1;
        ids.insert(entry.key.clone(), id);
        keys.push((entry.key.clone(), id));
    }

    let mut children: HashMap<accesskit::NodeId, Vec<accesskit::NodeId>> = HashMap::new();
    let mut top = Vec::new();
    let mut focus = root_id;
    for entry in recorded.iter() {
        let id = ids[entry.key.as_str()];
        if let Some(parent) = entry.parent.as_ref().and_then(|key| ids.get(key)) {
            children.entry(*parent).or_default().push(id);
        } else {
            top.push(id);
        }
        // A focused descendant overrides its focused container (gpui's aria-active-descendant).
        if entry.focused && (entry.parent.is_some() || focus == root_id) {
            focus = id;
        }
    }

    let mut nodes = Vec::new();
    for entry in recorded.iter() {
        let id = ids[entry.key.as_str()];
        let mut node = entry.node.clone();
        let mut child_ids = Vec::new();
        for child in &entry.children {
            let child_id = accesskit::NodeId(next);
            next += 1;
            child_ids.push(child_id);
            nodes.push((child_id, child.clone()));
        }
        child_ids.extend(children.remove(&id).into_iter().flatten());
        node.set_children(child_ids);
        nodes.push((id, node));
    }
    let mut root = accesskit::Node::new(accesskit::Role::Window);
    root.set_children(top);
    nodes.push((root_id, root));
    let update = accesskit::TreeUpdate {
        nodes,
        tree: Some(TreeInfo::new(root_id)),
        tree_id: accesskit::TreeId::ROOT,
        focus,
    };
    (update, keys)
}
