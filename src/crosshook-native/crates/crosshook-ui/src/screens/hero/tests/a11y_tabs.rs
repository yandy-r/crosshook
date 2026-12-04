//! Accessibility audits of Hero Detail's Profiles and Launch options tab content (YAN-797): the
//! native replacement for Classic's `HeroDetailTabs` axe cases.

use accesskit_consumer::Tree;
use crosshook_widgets::a11y::snapshot;
use gpui::accesskit::Role;

use super::launch_options::open_with_options;
use super::profile_navigation::open_editor_with;
use super::*;
use crate::screens::a11y_names::{audit, named, recorded};

/// Whether the control recorded as `key` states a selection, and whether it is selected.
fn selection(cx: &mut VisualTestContext, key: &str) -> Option<bool> {
    cx.update(|window, cx| {
        snapshot::clear(cx);
        window.refresh();
    });
    cx.run_until_parked();
    let (update, keys) = cx.update(|_, cx| snapshot::tree(cx));
    let id = keys
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, id)| id.0)
        .unwrap_or_else(|| panic!("{key} is not drawn"));
    let tree = Tree::new(update, true);
    fn find(node: accesskit_consumer::Node<'_>, local: u64) -> Option<Option<bool>> {
        if (u128::from(node.id()) >> 64) as u64 == local {
            return Some(node.is_selected());
        }
        node.children().find_map(|child| find(child, local))
    }
    find(tree.state().root(), id).unwrap_or_else(|| panic!("{key} is in the tree"))
}

/// Classic: components.a11y.test.tsx › HeroDetailTabs accessibility › renders profiles tab
/// content ... and has no axe violations. The game's profile cards are list items that state
/// whether they are selected, the active one is, and the editor's controls and its actions bar
/// (rename, duplicate, delete) are named.
#[gpui::test]
fn the_profiles_tab_passes_the_audit_with_selectable_cards_and_named_actions(
    cx: &mut TestAppContext,
) {
    cx.update(|cx| cx.set_global(snapshot::Recorder::default()));
    let (_view, _editor, _backend, cx) = open_editor_with(cx, |_, _| {}, |_| {});

    let nodes = recorded(cx);
    for (key, name) in [
        ("hero.profile.0", "alpha - Alpha Quest"),
        ("hero.profile.1", "alpha-coop - Alpha Quest"),
    ] {
        assert_eq!(
            named(&nodes, key),
            (Role::ListItem, name.to_owned()),
            "{key}"
        );
    }
    assert_eq!(selection(cx, "hero.profile.0"), Some(true), "active");
    assert_eq!(selection(cx, "hero.profile.1"), Some(false));
    for action in ["rename", "duplicate", "delete"] {
        let (role, name) = named(&nodes, &format!("profile-workspace.{action}"));
        assert_eq!(role, Role::Button, "{action}");
        assert!(!name.trim().is_empty(), "{action} is named");
    }

    for scope in ["hero.", "profile-"] {
        let report = audit(cx, Some(scope));
        assert!(report.interactive > 0, "{scope}: {report:?}");
        report.assert_clean();
    }
}

/// Classic: components.a11y.test.tsx › HeroDetailTabs accessibility › renders launch-options tab
/// content ... and has no axe violations: the sub-tab strip, its tab list and the controls of
/// the shown sub-tab are named.
#[gpui::test]
fn the_launch_options_tab_passes_the_audit(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(snapshot::Recorder::default()));
    let (view, cx, _fake) = open_with_options(cx);
    enter_alpha(&view, cx);
    hero(&view, cx).update(cx, |s, cx| {
        s.send(
            crosshook_view_model::hero::HeroIntent::SelectTab(HeroTab::LaunchOptions),
            cx,
        );
    });
    settle(cx);
    assert!(
        cx.debug_bounds("launch.options").is_some(),
        "the sub-tabs are drawn"
    );

    let nodes = recorded(cx);
    let (role, name) = named(&nodes, "launch.tab.0");
    assert_eq!(role, Role::Tab);
    assert!(!name.trim().is_empty());

    for scope in ["hero.", "launch."] {
        let report = audit(cx, Some(scope));
        assert!(report.interactive > 0, "{scope}: {report:?}");
        report.assert_clean();
    }
}
