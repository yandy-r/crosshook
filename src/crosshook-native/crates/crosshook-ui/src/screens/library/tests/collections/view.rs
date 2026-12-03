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

#[gpui::test]
fn a_superseded_member_read_does_not_overwrite_a_newer_one(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    seed(&store);
    store.0.borrow_mut().hold_members = true;
    open_view(&view, cx, "nav.collection.rpg");
    // A membership change, then a reload: the second read sees gamma too.
    store
        .0
        .borrow_mut()
        .members
        .push(("rpg".into(), "gamma".into()));
    view.update(cx, Shell::reload_collections);
    cx.run_until_parked();
    let mut held = std::mem::take(&mut store.0.borrow_mut().held_members);
    assert_eq!(held.len(), 2);
    let _ = held.remove(1).send(());
    cx.run_until_parked();
    let _ = held.remove(0).send(());
    cx.run_until_parked();
    assert_eq!(
        members(&view, cx),
        Some(vec![
            "alpha".to_owned(),
            "beta".to_owned(),
            "gamma".to_owned()
        ])
    );
}

#[gpui::test]
fn a_successful_member_read_clears_an_earlier_failure(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    seed(&store);
    store.0.borrow_mut().fail_members = 1;
    open_view(&view, cx, "nav.collection.rpg");
    let error = view.read_with(cx, |shell, _| shell.collection_view_members_error());
    assert!(error.is_some(), "the failed read is shown");
    view.update(cx, Shell::reload_collections);
    cx.run_until_parked();
    let error = view.read_with(cx, |shell, _| shell.collection_view_members_error());
    assert_eq!(error, None, "a later success clears it");
    assert_eq!(
        members(&view, cx),
        Some(vec!["alpha".to_owned(), "beta".to_owned()])
    );
}

#[gpui::test]
fn members_follow_a_library_change_while_the_view_is_open(cx: &mut TestAppContext) {
    let (view, cx, store, harness) = open_with_collections_and_harness(cx);
    seed(&store);
    open_view(&view, cx, "nav.collection.rpg");
    assert_eq!(
        members(&view, cx),
        Some(vec!["alpha".to_owned(), "beta".to_owned()])
    );
    // The Library now lists `ghost`: the open view shows it without a new member read.
    harness
        .backend
        .borrow_mut()
        .cards
        .push(super::super::card("ghost", "Ghost Game", ""));
    harness
        .events
        .send(UiEvent::ProfilesChanged {
            names: vec!["ghost".into()],
            favorite_only: false,
        })
        .expect("send");
    cx.run_until_parked();
    assert_eq!(
        members(&view, cx),
        Some(vec![
            "alpha".to_owned(),
            "beta".to_owned(),
            "ghost".to_owned()
        ])
    );
}

#[gpui::test]
fn a_failed_refresh_with_unchanged_members_shows_its_error(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    seed(&store);
    open_view(&view, cx, "nav.collection.rpg");
    assert!(cx.debug_bounds("collections.view.error").is_none());
    // The refresh fails: the members stay as they were, and the error is drawn.
    store.0.borrow_mut().fail_members = 1;
    view.update(cx, Shell::reload_collections);
    cx.run_until_parked();
    assert_eq!(
        members(&view, cx),
        Some(vec!["alpha".to_owned(), "beta".to_owned()])
    );
    assert!(
        cx.debug_bounds("collections.view.error").is_some(),
        "the member-read error is drawn"
    );
}
