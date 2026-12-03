//! How the open list is announced: a list box named like the select, its options with their
//! selected state, and the trigger's expanded state.

use accesskit_consumer::Tree;
use gpui::{accesskit, TestAppContext, VisualTestContext};

use super::{keys, open_view, option_prefix};
use crate::a11y::snapshot::{self, Recorder};

/// What a screen reader learns about one recorded node.
#[derive(Debug, PartialEq)]
struct Seen {
    role: accesskit::Role,
    name: Option<String>,
    expanded: Option<bool>,
    selected: Option<bool>,
}

fn seen(cx: &mut VisualTestContext, key: &str) -> Option<Seen> {
    let (update, keys) = cx.update(|_, cx| snapshot::tree(cx));
    let index = keys.iter().position(|(k, _)| k == key)?;
    let tree = Tree::new(update, true);
    let state = tree.state();
    let node = state.root().children().nth(index)?;
    Some(Seen {
        role: node.role(),
        name: node.label(),
        expanded: node.data().is_expanded(),
        selected: node.is_selected(),
    })
}

#[gpui::test]
fn the_open_list_is_announced_as_a_list_box_with_its_selected_option(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(Recorder::default()));
    let (view, cx) = open_view(cx, Some("ge"));
    keys(cx, "tab");
    assert_eq!(
        seen(cx, "runner").map(|s| (s.role, s.name, s.expanded)),
        Some((
            accesskit::Role::ComboBox,
            Some("Proton version".into()),
            Some(false)
        ))
    );

    keys(cx, "enter");
    let prefix = option_prefix(&view, cx);
    assert_eq!(
        seen(cx, "runner").and_then(|s| s.expanded),
        Some(true),
        "the trigger is expanded while the list is open"
    );
    let list = seen(cx, &format!("{prefix}listbox")).expect("the list box was recorded");
    assert_eq!(list.role, accesskit::Role::ListBox);
    assert_eq!(list.name.as_deref(), Some("Proton version"));
    assert_eq!(
        seen(cx, &format!("{prefix}option-2")),
        Some(Seen {
            role: accesskit::Role::ListBoxOption,
            name: Some("GE-Proton".into()),
            expanded: None,
            selected: Some(true),
        })
    );
    assert_eq!(
        seen(cx, &format!("{prefix}option-0")).and_then(|s| s.selected),
        Some(false)
    );

    keys(cx, "escape");
    assert_eq!(seen(cx, "runner").and_then(|s| s.expanded), Some(false));
}
