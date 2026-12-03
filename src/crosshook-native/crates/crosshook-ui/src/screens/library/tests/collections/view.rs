//! The collection view modal (Classic `CollectionViewModal`), opened from a sidebar row:
//! members joined with the Library, search, Escape (`collections.spec.ts` "open and close
//! CollectionViewModal"), a member's Edit, and the two-step delete.

use super::*;

fn open_view(view: &Entity<Shell>, cx: &mut VisualTestContext, id: &'static str) {
    focus(view, cx, id);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(depth(view, cx), 1, "the view modal is open");
}

fn members(view: &Entity<Shell>, cx: &mut VisualTestContext) -> Option<Vec<String>> {
    view.read_with(cx, |shell, _| shell.collection_view_members())
}

fn seed(store: &FakeCollections) {
    let mut store = store.0.borrow_mut();
    store.members = vec![
        ("rpg".into(), "alpha".into()),
        ("rpg".into(), "beta".into()),
        // Not a Library profile: hidden, as in Classic.
        ("rpg".into(), "ghost".into()),
    ];
}

#[gpui::test]
fn a_row_opens_the_view_and_escape_returns_to_the_row(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    seed(&store);
    open_view(&view, cx, "nav.collection.rpg");
    assert_eq!(
        members(&view, cx),
        Some(vec!["alpha".to_owned(), "beta".to_owned()])
    );
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(depth(&view, cx), 0);
    assert_eq!(
        focused(&view, cx),
        Some(FocusId::from("nav.collection.rpg"))
    );
    assert!(store.0.borrow().writes.is_empty(), "viewing writes nothing");
}

#[gpui::test]
fn the_search_filters_members_by_profile_or_game(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    seed(&store);
    open_view(&view, cx, "nav.collection.rpg");
    // Edit → Close → the search field.
    cx.simulate_keystrokes("tab tab");
    cx.simulate_input("racer");
    cx.run_until_parked();
    assert_eq!(members(&view, cx), Some(vec!["beta".to_owned()]));
    cx.simulate_input("zzz");
    cx.run_until_parked();
    assert_eq!(members(&view, cx), Some(Vec::new()));
}

#[gpui::test]
fn an_empty_collection_lists_no_members(cx: &mut TestAppContext) {
    let (view, cx, _store) = open_with_collections(cx);
    open_view(&view, cx, "nav.collection.coop");
    assert_eq!(members(&view, cx), Some(Vec::new()));
}

#[gpui::test]
fn a_members_edit_goes_where_the_cards_edit_goes(cx: &mut TestAppContext) {
    let (view, cx, store, harness) = open_with_collections_and_harness(cx);
    seed(&store);
    open_view(&view, cx, "nav.collection.rpg");
    // Edit → Close → search → alpha's Open → Launch → Edit.
    cx.simulate_keystrokes("tab tab tab tab tab enter");
    cx.run_until_parked();
    assert_eq!(depth(&view, cx), 0, "the view closed");
    assert_eq!(
        *harness.details.borrow(),
        [("alpha".to_owned(), DetailTab::Profiles)]
    );
}

/// Tabs through the open modal until a control whose id ends in `.{suffix}` has focus.
fn tab_to(view: &Entity<Shell>, cx: &mut VisualTestContext, suffix: &str) {
    let wanted = format!(".{suffix}");
    for _ in 0..16 {
        let on = focused(view, cx).is_some_and(|id| id.as_str().ends_with(&wanted));
        if on {
            return;
        }
        cx.simulate_keystrokes("tab");
        cx.run_until_parked();
    }
    panic!("no control ending in {wanted}");
}

#[gpui::test]
fn delete_needs_a_second_press_and_cancel_disarms(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    open_view(&view, cx, "nav.collection.coop");
    tab_to(&view, cx, "delete");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(depth(&view, cx), 1, "the first press only arms");
    assert!(store.0.borrow().all.iter().any(|row| row.id == "coop"));
    // Cancel disarms: the next Delete press arms again instead of deleting.
    tab_to(&view, cx, "cancel-delete");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    tab_to(&view, cx, "delete");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(
        store.0.borrow().all.iter().any(|row| row.id == "coop"),
        "after Cancel one press only arms again"
    );
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(depth(&view, cx), 0, "confirming deletes and closes");
    assert!(store.0.borrow().all.iter().all(|row| row.id != "coop"));
    let ids: Vec<String> = view.read_with(cx, |shell, _| {
        shell
            .collection_rows()
            .iter()
            .map(|row| row.id.clone())
            .collect()
    });
    assert_eq!(ids, ["rpg"]);
}
