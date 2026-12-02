//! AccessKit-tree regressions for Hero Detail (M2-14 Orca follow-ups).

use accesskit_consumer::{Node, Tree};
use crosshook_widgets::a11y::snapshot;
use gpui::TestAppContext;

use super::{enter_alpha, open};

/// Hero's tab list is named (M2-14, YAN-2807), as the editor's "Profile sections" is, and so is
/// the console's beside it.
#[gpui::test]
fn the_hero_tab_list_is_named(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(snapshot::Recorder::default()));
    let (view, cx, _) = open(cx);
    enter_alpha(&view, cx);
    cx.update(|window, cx| {
        snapshot::clear(cx);
        window.refresh();
    });
    cx.run_until_parked();
    let (update, _) = cx.update(|_, cx| snapshot::tree(cx));
    let tree = Tree::new(update, true);
    let state = tree.state();
    fn tab_lists(node: Node<'_>, out: &mut Vec<Option<String>>) {
        if node.role() == gpui::accesskit::Role::TabList {
            out.push(node.label());
        }
        for child in node.children() {
            tab_lists(child, out);
        }
    }
    let mut names = Vec::new();
    tab_lists(state.root(), &mut names);
    assert!(
        names.contains(&Some(super::super::TABS_LABEL.to_owned())),
        "{names:?}"
    );
    assert!(
        names
            .iter()
            .all(|name| name.as_deref().is_some_and(|n| !n.is_empty())),
        "every tab list on the page is named: {names:?}"
    );
}
