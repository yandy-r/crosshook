//! AccessKit-tree regressions for Hero Detail (M2-14 Orca follow-ups).

use accesskit_consumer::{Node, Tree};
use crosshook_widgets::a11y::snapshot;
use gpui::{TestAppContext, VisualTestContext};

use super::{enter_alpha, focus, open, settle, tab_focus_id, BACK_ID, EDIT_ID, LAUNCH_ID};
use crate::screens::a11y_names::{audit, named, recorded};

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

/// Classic: components.a11y.test.tsx › GameDetail accessibility, HeroDetailHeader accessibility.
/// Hero Detail's recorded controls all carry a role and a name, and the header's quick actions
/// are the buttons Classic's `HeroDetailHeader` names: Back, Launch, Favorite, Edit profile.
#[gpui::test]
fn hero_detail_passes_the_audit_and_names_the_header_actions(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(snapshot::Recorder::default()));
    let (view, cx, _) = open(cx);
    enter_alpha(&view, cx);

    let nodes = recorded(cx);
    for (key, name) in [
        (BACK_ID, "Back"),
        (LAUNCH_ID, "Launch"),
        (super::super::header::FAVORITE_ID, "Favorite"),
        (EDIT_ID, "Edit profile"),
    ] {
        assert_eq!(
            named(&nodes, key),
            (gpui::accesskit::Role::Button, name.to_owned()),
            "{key}"
        );
    }

    let report = audit(cx, Some("hero."));
    assert!(report.interactive >= 5, "{report:?}");
    report.assert_clean();
}

/// The `(name, selected)` of every tab of Hero's strip (the `hero.tab.N` controls).
fn strip_tabs(cx: &mut VisualTestContext) -> Vec<(String, Option<bool>)> {
    cx.update(|window, cx| {
        snapshot::clear(cx);
        window.refresh();
    });
    cx.run_until_parked();
    let (update, keys) = cx.update(|_, cx| snapshot::tree(cx));
    let tree = Tree::new(update, true);
    let state = tree.state();
    fn collect(
        node: Node<'_>,
        keys: &[(String, gpui::accesskit::NodeId)],
        out: &mut Vec<(String, (String, Option<bool>))>,
    ) {
        // The consumer packs the tree's local id into the high half.
        let local = (u128::from(node.id()) >> 64) as u64;
        let key = keys.iter().find(|(_, id)| id.0 == local);
        if let Some((key, _)) = key.filter(|(key, _)| key.starts_with("hero.tab.")) {
            out.push((
                key.clone(),
                (node.label().unwrap_or_default(), node.is_selected()),
            ));
        }
        for child in node.children() {
            collect(child, keys, out);
        }
    }
    let mut tabs = Vec::new();
    collect(state.root(), &keys, &mut tabs);
    tabs.sort_by(|a, b| a.0.cmp(&b.0));
    tabs.into_iter().map(|(_, tab)| tab).collect()
}

/// Classic: components.a11y.test.tsx › HeroDetailTabs accessibility: every tab of the strip is
/// named and exactly one is selected, and selecting another moves the selection.
#[gpui::test]
fn every_hero_tab_is_named_and_exactly_one_is_selected(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(snapshot::Recorder::default()));
    let (view, cx, _) = open(cx);
    enter_alpha(&view, cx);

    let tabs = strip_tabs(cx);
    assert_eq!(tabs.len(), 6, "{tabs:?}");
    assert!(
        tabs.iter().all(|(name, _)| !name.trim().is_empty()),
        "every tab is named: {tabs:?}"
    );
    let selected = |tabs: &[(String, Option<bool>)]| -> Vec<String> {
        tabs.iter()
            .filter(|(_, selected)| *selected == Some(true))
            .map(|(name, _)| name.clone())
            .collect()
    };
    assert!(
        tabs.iter().all(|(_, selected)| selected.is_some()),
        "every tab states its selection: {tabs:?}"
    );
    assert_eq!(selected(&tabs), [tabs[0].0.clone()], "Overview is shown");

    focus(&view, cx, tab_focus_id(0));
    cx.simulate_keystrokes("right");
    settle(cx);
    let tabs = strip_tabs(cx);
    assert_eq!(selected(&tabs), [tabs[1].0.clone()], "{tabs:?}");
}
