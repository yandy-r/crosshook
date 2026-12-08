//! AccessKit-tree regressions for the Library's virtual grid and list.

use crate::gpui_test_node::Node;
use accesskit_consumer::{common_filter, Tree};
use crosshook_view_model::library::{LibraryIntent, LibraryViewMode};
use crosshook_widgets::a11y::snapshot;
use gpui::{accesskit, TestAppContext, VisualTestContext};

use super::{focus, library_backend, open, send};

fn find<'a>(node: Node<'a>, predicate: impl Fn(&Node<'a>) -> bool + Copy) -> Option<Node<'a>> {
    if predicate(&node) {
        return Some(node);
    }
    for child in node.children() {
        if let Some(found) = find(child, predicate) {
            return Some(found);
        }
    }
    None
}

fn assert_items(
    cx: &mut VisualTestContext,
    container_role: accesskit::Role,
    focused_name: &str,
    selected_name: Option<&str>,
) {
    cx.update(|window, _| {
        window.refresh();
    });
    cx.run_until_parked();
    let (update, keys) = cx.update(|_, cx| snapshot::tree(cx));
    let focused_key = keys
        .iter()
        .find(|(_, id)| *id == update.focus)
        .map(|(key, _)| key.clone());
    let tree = Tree::new(update, true);
    let state = tree.state();
    let container = find(state.root(), |node| {
        node.role() == container_role && node.label().as_deref() == Some("Games")
    })
    .expect("the named Library grid/list");
    let items: Vec<_> = container
        .children()
        .filter(|node| node.role() == accesskit::Role::ListItem)
        .collect();
    let names: Vec<_> = items.iter().filter_map(Node::label).collect();
    assert!(names.len() >= 2, "only visible items need nodes: {names:?}");
    assert_eq!(&names[..2], ["Alpha Quest", "Beta Racer"]);
    assert!(items.iter().all(|node| node.is_selected().is_some()
        && node.supports_action(accesskit::Action::Click, &common_filter)));
    let selected: Vec<_> = items
        .iter()
        .filter(|node| node.is_selected() == Some(true))
        .filter_map(Node::label)
        .collect();
    assert_eq!(
        selected,
        selected_name
            .map(str::to_owned)
            .into_iter()
            .collect::<Vec<_>>()
    );

    let action_names: Vec<_> = items[0]
        .children()
        .filter(|node| node.role() == accesskit::Role::Button)
        .filter_map(|node| Node::label(&node))
        .collect();
    for expected in [
        "Launch Alpha Quest",
        "Favorite Alpha Quest",
        "View details for Alpha Quest",
        "Edit Alpha Quest",
    ] {
        assert!(
            action_names.iter().any(|name| name == expected),
            "{action_names:?}"
        );
    }
    assert_eq!(
        state.focus().and_then(|node| node.label()).as_deref(),
        Some(focused_name),
        "focused record: {focused_key:?}"
    );
}

/// Classic: components.a11y.test.tsx › LibraryCard accessibility, in the grid.
#[gpui::test]
fn grid_items_expose_names_selection_actions_and_the_cursor(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(snapshot::Recorder::default()));
    let (view, cx, _) = open(cx, library_backend(), true);
    focus(&view, cx, "library.grid");
    assert_items(cx, accesskit::Role::Grid, "Alpha Quest", None);
    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    assert_items(cx, accesskit::Role::Grid, "Beta Racer", Some("Beta Racer"));
}

#[gpui::test]
fn the_card_context_menu_names_its_target(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(snapshot::Recorder::default()));
    let (view, cx, _) = open(cx, library_backend(), true);
    focus(&view, cx, "library.grid");
    cx.simulate_keystrokes("menu");
    cx.run_until_parked();
    let (update, _) = cx.update(|_, cx| snapshot::tree(cx));
    let tree = Tree::new(update, true);
    let state = tree.state();
    let menu = find(state.root(), |node| node.role() == accesskit::Role::Menu)
        .expect("the open card menu");
    assert_eq!(menu.label().as_deref(), Some("Alpha Quest actions"));
}

/// Classic: components.a11y.test.tsx › LibraryListRow accessibility: each row is a named list
/// item stating its selection, with named Launch, Favorite, details and Edit buttons.
#[gpui::test]
fn list_items_expose_names_selection_actions_and_the_cursor(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(snapshot::Recorder::default()));
    let (view, cx, _) = open(cx, library_backend(), true);
    send(&view, cx, LibraryIntent::SetViewMode(LibraryViewMode::List));
    focus(&view, cx, "library.list");
    assert_items(cx, accesskit::Role::List, "Alpha Quest", None);
    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    assert_items(cx, accesskit::Role::List, "Beta Racer", Some("Beta Racer"));
}

#[gpui::test]
fn the_favorite_button_is_disabled_without_a_metadata_store(cx: &mut TestAppContext) {
    for available in [true, false] {
        cx.update(|cx| cx.set_global(snapshot::Recorder::default()));
        let (view, vcx, _) = open(cx, library_backend(), available);
        focus(&view, vcx, "library.grid");
        vcx.update(|window, _| window.refresh());
        vcx.run_until_parked();
        let (update, _) = vcx.update(|_, cx| snapshot::tree(cx));
        let tree = Tree::new(update, true);
        let state = tree.state();
        let favorite = find(state.root(), |node| {
            node.role() == accesskit::Role::Button
                && node.label().as_deref() == Some("Favorite Alpha Quest")
        })
        .expect("Alpha Quest's favorite button");
        assert_eq!(favorite.is_disabled(), !available, "available: {available}");
    }
}

/// The search field is one entry named "Search games" carrying what was typed (M2-14, YAN-2804):
/// the focus wrapper adds no second entry around Kit's input.
#[gpui::test]
fn the_search_field_is_one_named_entry_with_its_text(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(snapshot::Recorder::default()));
    let (view, cx, _) = open(cx, library_backend(), true);
    focus(&view, cx, super::super::toolbar::SEARCH_ID);
    cx.simulate_input("alp");
    cx.run_until_parked();
    cx.update(|window, cx| {
        snapshot::clear(cx);
        window.refresh();
    });
    cx.run_until_parked();
    let (update, _) = cx.update(|_, cx| snapshot::tree(cx));
    let tree = Tree::new(update, true);
    let state = tree.state();
    fn entries(node: Node<'_>, out: &mut Vec<(Option<String>, Option<String>)>) {
        if node.role() == accesskit::Role::TextInput {
            out.push((node.label(), node.value()));
        }
        for child in node.children() {
            entries(child, out);
        }
    }
    let mut found = Vec::new();
    entries(state.root(), &mut found);
    assert_eq!(
        found,
        [(Some("Search games".to_owned()), Some("alp".to_owned()))]
    );
}
