//! Test support: an axe-like audit of the recorded accessibility tree (YAN-797), the native
//! replacement for Classic's jest-axe suites.
//!
//! [`audit`] walks the tree [`super::snapshot::tree`] builds and reports what a screen reader
//! user would trip over:
//!
//! - an interactive node (a control role, or one that takes `Click` or `Focus`) with no name,
//!   or with a generic role (`Unknown`, `GenericContainer`) that says nothing about it;
//! - a dialog without a name or without the modal flag;
//! - a list box, tab list, grid, alert or status without a name.
//!
//! A Kit text input records its real node as `<id>.kit` next to the focus layer's `<id>`
//! wrapper; the pair counts as one control. Kit owns the real node, so when `<id>.kit` is
//! recorded it must itself be named; the wrapper's name only counts when no `.kit` is recorded.
//! The announcer's live regions (`live.*`) are unnamed by design and skipped.
//!
//! The audit sees only what is recorded. A node drawn as a plain `div` with a role, or a
//! clickable `div` with no role at all, is invisible to it unless the screen records it
//! (`snapshot::record_element`), so a clean report says nothing about unrecorded nodes.

use gpui::accesskit::{Action, Node, NodeId, Role, TreeUpdate};

/// One problem the audit found, keyed by the recorded key (usually the focus id).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Violation {
    /// The recorded key, or `<parent key>/<role>` for a synthetic child.
    pub key: String,
    /// The node's role.
    pub role: Role,
    /// What is wrong.
    pub problem: Problem,
}

/// The kinds of problem [`audit`] reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// A node that requires a name has a blank name.
    Unnamed,
    /// An interactive node whose role tells a screen reader nothing.
    GenericRole,
    /// A dialog without the modal flag, so focus is not announced as trapped.
    NotModal,
}

/// What [`audit`] saw: how many interactive nodes and dialogs it checked, and the violations.
#[derive(Clone, Debug, Default)]
pub struct Report {
    /// Interactive nodes checked (a Kit input and its wrapper count once).
    pub interactive: usize,
    /// Dialogs checked.
    pub dialogs: usize,
    /// Everything that failed.
    pub violations: Vec<Violation>,
}

impl Report {
    /// Panics with every violation, so one run lists all of them.
    #[track_caller]
    pub fn assert_clean(&self) {
        assert!(
            self.violations.is_empty(),
            "accessibility audit found {} violation(s):\n{}",
            self.violations.len(),
            self.violations
                .iter()
                .map(|v| format!("  {} ({:?}): {:?}", v.key, v.role, v.problem))
                .collect::<Vec<_>>()
                .join("\n")
        );
    }
}

const CONTROLS: &[Role] = &[
    Role::Button,
    Role::CheckBox,
    Role::Switch,
    Role::ComboBox,
    Role::Slider,
    Role::SpinButton,
    Role::RadioButton,
    Role::TextInput,
    Role::PasswordInput,
    Role::MultilineTextInput,
    Role::SearchInput,
    Role::Link,
    Role::Tab,
    Role::MenuItem,
    Role::MenuItemCheckBox,
    Role::MenuItemRadio,
    Role::ListBoxOption,
    Role::TreeItem,
    Role::Splitter,
    Role::DisclosureTriangle,
];

const NAMED_CONTAINERS: &[Role] = &[
    Role::ListBox,
    Role::TabList,
    Role::Grid,
    Role::Alert,
    Role::Status,
];

const DIALOGS: &[Role] = &[Role::Dialog, Role::AlertDialog];

/// A node's accessible name as the AT-SPI adapter computes it: a label's name is its value.
fn name(node: &Node) -> Option<&str> {
    let name = if node.role() == Role::Label {
        node.value()
    } else {
        node.label()
    };
    name.filter(|n| !n.trim().is_empty())
}

fn interactive(node: &Node) -> bool {
    CONTROLS.contains(&node.role())
        || node.supports_action(Action::Click)
        || node.supports_action(Action::Focus)
}

/// Audits the recorded tree `update` (with its `keys`, both from `snapshot::tree`). With a
/// `scope`, only recorded keys starting with it, and their synthetic children, are checked.
pub fn audit(update: &TreeUpdate, keys: &[(String, NodeId)], scope: Option<&str>) -> Report {
    let key_of = |id: NodeId| keys.iter().find(|(_, k)| *k == id).map(|(key, _)| key);
    let recorded = |key: &str| keys.iter().any(|(k, _)| k == key);
    let named_key = |key: &str| {
        keys.iter().any(|(k, id)| {
            k == key
                && update
                    .nodes
                    .iter()
                    .any(|(nid, node)| nid == id && name(node).is_some())
        })
    };
    // Synthetic children carry no key of their own: report them under their parent's.
    let mut parent_key = std::collections::HashMap::new();
    for (id, node) in &update.nodes {
        if let Some(key) = key_of(*id) {
            for child in node.children() {
                if key_of(*child).is_none() {
                    parent_key.insert(*child, key.clone());
                }
            }
        }
    }

    let mut report = Report::default();
    for (id, node) in &update.nodes {
        let key = match (key_of(*id), parent_key.get(id)) {
            (Some(key), _) => key.clone(),
            (None, Some(parent)) => format!("{parent}/{:?}", node.role()),
            (None, None) => continue, // the window root
        };
        if key.starts_with("live.") || scope.is_some_and(|s| !key.starts_with(s)) {
            continue;
        }
        let mut fail = |problem| {
            report.violations.push(Violation {
                key: key.clone(),
                role: node.role(),
                problem,
            });
        };
        if DIALOGS.contains(&node.role()) {
            report.dialogs += 1;
            if name(node).is_none() {
                fail(Problem::Unnamed);
            }
            if !node.is_modal() {
                fail(Problem::NotModal);
            }
        } else if NAMED_CONTAINERS.contains(&node.role()) {
            if name(node).is_none() {
                fail(Problem::Unnamed);
            }
        } else if interactive(node) {
            // `<id>` wrapper and `<id>.kit` input: one control, counted at the wrapper.
            if let Some(wrapper) = key.strip_suffix(".kit") {
                if recorded(wrapper) {
                    continue;
                }
            }
            report.interactive += 1;
            if matches!(node.role(), Role::Unknown | Role::GenericContainer) {
                fail(Problem::GenericRole);
            }
            // Kit owns the real node: its name decides when it exists, else the wrapper's.
            let kit = format!("{key}.kit");
            let named = if recorded(&kit) {
                named_key(&kit)
            } else {
                name(node).is_some()
            };
            if !named {
                fail(Problem::Unnamed);
            }
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::a11y::TreeInfo;
    use gpui::accesskit::TreeId;

    fn node(role: Role, label: Option<&str>, actions: &[Action]) -> Node {
        let mut node = Node::new(role);
        if let Some(label) = label {
            node.set_label(label.to_owned());
        }
        for action in actions {
            node.add_action(*action);
        }
        node
    }

    fn update(entries: Vec<(&str, Node)>) -> (TreeUpdate, Vec<(String, NodeId)>) {
        let mut nodes = Vec::new();
        let mut keys = Vec::new();
        let mut top = Vec::new();
        for (i, (key, node)) in entries.into_iter().enumerate() {
            let id = NodeId(i as u64 + 1);
            nodes.push((id, node));
            keys.push((key.to_owned(), id));
            top.push(id);
        }
        let mut root = Node::new(Role::Window);
        root.set_children(top);
        nodes.push((NodeId(0), root));
        let update = TreeUpdate {
            nodes,
            tree: Some(TreeInfo::new(NodeId(0))),
            tree_id: TreeId::ROOT,
            focus: NodeId(0),
        };
        (update, keys)
    }

    fn problems(report: &Report) -> Vec<(&str, Problem)> {
        report
            .violations
            .iter()
            .map(|v| (v.key.as_str(), v.problem))
            .collect()
    }

    #[test]
    fn named_controls_and_modal_dialogs_pass() {
        let mut dialog = node(Role::Dialog, Some("Confirm"), &[]);
        dialog.set_modal();
        let (update, keys) = update(vec![
            ("save", node(Role::Button, Some("Save"), &[Action::Click])),
            ("tabs", node(Role::TabList, Some("Sections"), &[])),
            ("confirm.dialog", dialog),
            ("live.polite", node(Role::Status, None, &[])),
            ("text", node(Role::Label, None, &[])),
        ]);
        let report = audit(&update, &keys, None);
        report.assert_clean();
        assert_eq!((report.interactive, report.dialogs), (1, 1));
    }

    #[test]
    fn alert_and_status_regions_require_names() {
        let (update, keys) = update(vec![
            ("error", node(Role::Alert, None, &[])),
            ("summary", node(Role::Status, Some(" "), &[])),
            ("success", node(Role::Status, Some("Import complete"), &[])),
            ("live.assertive", node(Role::Alert, None, &[])),
        ]);
        assert_eq!(
            problems(&audit(&update, &keys, None)),
            vec![("error", Problem::Unnamed), ("summary", Problem::Unnamed)],
        );
    }

    #[test]
    fn unnamed_generic_and_non_modal_nodes_fail() {
        let (update, keys) = update(vec![
            ("icon", node(Role::Button, None, &[Action::Click])),
            (
                "div",
                node(Role::GenericContainer, Some("Open"), &[Action::Click]),
            ),
            ("menu.dialog", node(Role::Dialog, None, &[])),
            ("list", node(Role::ListBox, Some("  "), &[])),
        ]);
        let report = audit(&update, &keys, None);
        assert_eq!(
            problems(&report),
            [
                ("icon", Problem::Unnamed),
                ("div", Problem::GenericRole),
                ("menu.dialog", Problem::Unnamed),
                ("menu.dialog", Problem::NotModal),
                ("list", Problem::Unnamed),
            ]
        );
    }

    #[test]
    fn a_kit_input_counts_once_and_its_kit_node_must_be_named() {
        let (update, keys) = update(vec![
            ("search", node(Role::TextInput, None, &[Action::Focus])),
            (
                "search.kit",
                node(Role::TextInput, Some("Search"), &[Action::Focus]),
            ),
            // A named wrapper does not make up for an unnamed Kit node.
            (
                "filter",
                node(Role::TextInput, Some("Filter"), &[Action::Focus]),
            ),
            ("filter.kit", node(Role::TextInput, None, &[Action::Focus])),
            // Without a Kit node, the wrapper's own name counts.
            (
                "plain",
                node(Role::TextInput, Some("Plain"), &[Action::Focus]),
            ),
            ("bare", node(Role::TextInput, None, &[Action::Focus])),
        ]);
        let report = audit(&update, &keys, None);
        assert_eq!(report.interactive, 4);
        assert_eq!(
            problems(&report),
            [("filter", Problem::Unnamed), ("bare", Problem::Unnamed)]
        );
    }

    #[test]
    fn a_scope_limits_the_audit_to_its_keys() {
        let (update, keys) = update(vec![
            ("a.ok", node(Role::Button, Some("OK"), &[Action::Click])),
            ("b.bad", node(Role::Button, None, &[Action::Click])),
        ]);
        let report = audit(&update, &keys, Some("a."));
        report.assert_clean();
        assert_eq!(report.interactive, 1);
    }
}
