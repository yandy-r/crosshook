//! The card menu's Add to collection (YAN-2722), driven through the real shell with a fake
//! collections port: membership toggles, New collection…, focus return, grid and list.

use crosshook_view_model::library::collections::{CollectionRow, CollectionSummary};

use super::*;
use crate::bridge::CollectionsPort;

/// What the fake collections store holds and saw.
#[derive(Default)]
struct Store {
    all: Vec<CollectionSummary>,
    /// `(collection id, profile)` memberships.
    members: Vec<(String, String)>,
    reads: usize,
    writes: Vec<(String, String, bool)>,
    created: Vec<String>,
    /// While true, `create` waits for `create_release`.
    hold_create: bool,
    create_release: Option<tokio::sync::oneshot::Sender<String>>,
    /// How many `set_description` calls fail before one succeeds.
    fail_descriptions: usize,
    /// Every `set_description` call, in order.
    descriptions: Vec<(String, Option<String>)>,
    /// While true, `list` answers only when its sender in `held_lists` fires.
    hold_lists: bool,
    held_lists: Vec<tokio::sync::oneshot::Sender<()>>,
}

#[derive(Clone, Default)]
struct FakeCollections(Rc<RefCell<Store>>);

impl FakeCollections {
    fn release_create(&self, id: String) {
        if let Some(sender) = self.0.borrow_mut().create_release.take() {
            let _ = sender.send(id);
        }
    }
}

impl CollectionsPort for FakeCollections {
    fn available(&self) -> bool {
        true
    }

    fn assignment(
        &self,
        profile: String,
    ) -> LocalFuture<Result<(Vec<CollectionSummary>, Vec<String>), ServiceError>> {
        let mut store = self.0.borrow_mut();
        store.reads += 1;
        let member_of = store
            .members
            .iter()
            .filter(|(_, name)| *name == profile)
            .map(|(id, _)| id.clone())
            .collect();
        Box::pin(ready(Ok((store.all.clone(), member_of))))
    }

    fn set_member(
        &self,
        collection_id: String,
        profile: String,
        member: bool,
    ) -> LocalFuture<Result<(), ServiceError>> {
        let mut store = self.0.borrow_mut();
        store
            .writes
            .push((collection_id.clone(), profile.clone(), member));
        let entry = (collection_id, profile);
        store.members.retain(|existing| *existing != entry);
        if member {
            store.members.push(entry);
        }
        Box::pin(ready(Ok(())))
    }

    fn create(&self, name: String) -> LocalFuture<Result<String, ServiceError>> {
        let mut store = self.0.borrow_mut();
        if store.hold_create {
            let (sender, receiver) = tokio::sync::oneshot::channel();
            store.create_release = Some(sender);
            let held = self.0.clone();
            return Box::pin(async move {
                let id = receiver.await.unwrap_or_else(|_| "held".to_owned());
                let mut store = held.borrow_mut();
                store.created.push(name.clone());
                store.all.push(CollectionSummary {
                    id: id.clone(),
                    name,
                });
                Ok(id)
            });
        }
        let id = format!("new-{}", store.created.len());
        store.created.push(name.clone());
        store.all.push(CollectionSummary {
            id: id.clone(),
            name,
        });
        Box::pin(ready(Ok(id)))
    }

    fn list(&self) -> LocalFuture<Result<Vec<CollectionRow>, ServiceError>> {
        let mut store = self.0.borrow_mut();
        // Snapshot now, so a held read answers with what the store held when it began.
        let rows: Vec<CollectionRow> = store
            .all
            .iter()
            .map(|row| CollectionRow {
                id: row.id.clone(),
                name: row.name.clone(),
                description: None,
                profile_count: store.members.iter().filter(|(id, _)| id == &row.id).count(),
            })
            .collect();
        if store.hold_lists {
            let (sender, receiver) = tokio::sync::oneshot::channel();
            store.held_lists.push(sender);
            return Box::pin(async move {
                let _ = receiver.await;
                Ok(rows)
            });
        }
        Box::pin(ready(Ok(rows)))
    }

    fn rename(&self, collection_id: String, name: String) -> LocalFuture<Result<(), ServiceError>> {
        let mut store = self.0.borrow_mut();
        if let Some(row) = store.all.iter_mut().find(|row| row.id == collection_id) {
            row.name = name;
        }
        Box::pin(ready(Ok(())))
    }

    fn delete(&self, collection_id: String) -> LocalFuture<Result<(), ServiceError>> {
        let mut store = self.0.borrow_mut();
        store.all.retain(|row| row.id != collection_id);
        store.members.retain(|(id, _)| id != &collection_id);
        Box::pin(ready(Ok(())))
    }

    fn set_description(
        &self,
        collection_id: String,
        description: Option<String>,
    ) -> LocalFuture<Result<(), ServiceError>> {
        let mut store = self.0.borrow_mut();
        store.descriptions.push((collection_id, description));
        if store.fail_descriptions > 0 {
            store.fail_descriptions -= 1;
            return Box::pin(ready(Err(ServiceError::new(
                crosshook_view_model::ServiceErrorKind::Unavailable,
                "description write failed",
            ))));
        }
        Box::pin(ready(Ok(())))
    }

    fn members(&self, collection_id: String) -> LocalFuture<Result<Vec<String>, ServiceError>> {
        let store = self.0.borrow();
        Box::pin(ready(Ok(store
            .members
            .iter()
            .filter(|(id, _)| id == &collection_id)
            .map(|(_, name)| name.clone())
            .collect())))
    }
}

fn open_with_collections(
    cx: &mut TestAppContext,
) -> (Entity<Shell>, &mut VisualTestContext, FakeCollections) {
    let (view, cx, store, _harness) = open_with_collections_and_harness(cx);
    (view, cx, store)
}

/// Like [`open_with_collections`], also returning the harness that records detail opens.
fn open_with_collections_and_harness(
    cx: &mut TestAppContext,
) -> (
    Entity<Shell>,
    &mut VisualTestContext,
    FakeCollections,
    Harness,
) {
    let store = FakeCollections::default();
    store.0.borrow_mut().all = vec![
        CollectionSummary {
            id: "rpg".into(),
            name: "RPGs".into(),
        },
        CollectionSummary {
            id: "coop".into(),
            name: "Co-op".into(),
        },
    ];
    let (mut host, harness) = shell_host(library_backend(), true);
    host.library.as_mut().expect("library").collections = Some(Rc::new(store.clone()));
    host.collections = Some(Rc::new(store.clone()));
    let (view, cx) = open_host(cx, host);
    cx.simulate_resize(size(px(1920.), px(1080.)));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    (view, cx, store, harness)
}

/// Card menu → Add to collection… → New collection… (the last row). The collection rows open
/// after an async read, so the keys go in two steps.
fn open_new_collection(cx: &mut VisualTestContext) {
    cx.simulate_keystrokes("shift-f10 a enter");
    cx.run_until_parked();
    cx.simulate_keystrokes("end enter");
    cx.run_until_parked();
}

fn depth(view: &Entity<Shell>, cx: &mut VisualTestContext) -> usize {
    view.read_with(cx, |shell, cx| shell.overlays().depth(cx))
}

fn focused(view: &Entity<Shell>, cx: &mut VisualTestContext) -> Option<FocusId> {
    view.read_with(cx, |shell, _| shell.focus().zones().focused().cloned())
}

#[gpui::test]
fn rows_toggle_membership_and_focus_returns_to_the_card(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    focus(&view, cx, super::super::grid::GRID_ID);
    cx.simulate_keystrokes("right");
    cx.run_until_parked();

    // Add to collection… is the item after Favorite; it reads the store and opens the rows.
    cx.simulate_keystrokes("shift-f10 a enter");
    cx.run_until_parked();
    assert_eq!(store.0.borrow().reads, 1, "one read per open");
    assert_eq!(
        depth(&view, cx),
        1,
        "the collection menu replaced the card menu"
    );
    cx.simulate_keystrokes("home enter");
    cx.run_until_parked();
    assert_eq!(
        store.0.borrow().writes,
        [("rpg".into(), "beta".into(), true)]
    );
    assert_eq!(depth(&view, cx), 0);
    assert_eq!(
        focused(&view, cx),
        Some(FocusId::from(super::super::grid::GRID_ID))
    );

    // Reopened, the same row now removes; the list view shares the path.
    send(&view, cx, LibraryIntent::SetViewMode(LibraryViewMode::List));
    focus(&view, cx, super::super::list::LIST_ID);
    cx.simulate_keystrokes("shift-f10 a enter");
    cx.run_until_parked();
    cx.simulate_keystrokes("home enter");
    cx.run_until_parked();
    assert_eq!(store.0.borrow().reads, 2, "fresh read on every open");
    assert_eq!(
        store.0.borrow().writes,
        [
            ("rpg".into(), "beta".into(), true),
            ("rpg".into(), "beta".into(), false)
        ]
    );
    assert_eq!(
        focused(&view, cx),
        Some(FocusId::from(super::super::list::LIST_ID))
    );
}

#[gpui::test]
fn new_collection_checks_the_name_creates_and_adds_the_game(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    focus(&view, cx, super::super::grid::GRID_ID);
    cx.simulate_keystrokes("right");
    cx.run_until_parked();

    // New collection… is the last row.
    open_new_collection(cx);
    assert_eq!(depth(&view, cx), 1, "the dialog is open");

    // A name another collection has cannot be created.
    cx.simulate_input(" RPGs ");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(store.0.borrow().created.is_empty());
    assert_eq!(depth(&view, cx), 1);

    cx.simulate_keystrokes("backspace backspace backspace backspace backspace backspace");
    cx.simulate_input("Racing");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let saved = store.0.borrow();
    assert_eq!(saved.created, ["Racing"]);
    assert_eq!(saved.writes, [("new-0".into(), "beta".into(), true)]);
    drop(saved);
    assert_eq!(depth(&view, cx), 0);
    assert_eq!(
        focused(&view, cx),
        Some(FocusId::from(super::super::grid::GRID_ID))
    );
}

#[gpui::test]
fn sidebar_creates_renames_and_deletes_collections(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    // The sidebar lists the store's collections; New Collection opens the dialog.
    focus(&view, cx, crate::shell::view::collections::NEW_ID);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(depth(&view, cx), 1, "the create dialog is open");
    cx.simulate_input("Racing");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(store.0.borrow().created, ["Racing"]);
    assert_eq!(depth(&view, cx), 0);

    // A row opens the view modal; its Edit (focused first) stacks the edit dialog.
    focus(&view, cx, "nav.collection.rpg");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(depth(&view, cx), 1, "the view modal is open");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        depth(&view, cx),
        2,
        "the edit dialog is stacked on the view"
    );
    cx.simulate_keystrokes("backspace backspace backspace backspace");
    cx.simulate_input("RPG 2");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(depth(&view, cx), 1, "saving returns to the view modal");
    assert_eq!(store.0.borrow().all[0].name, "RPG 2");

    // The edit dialog's own Delete: Name → description → Delete (arms), Delete again.
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(depth(&view, cx), 2);
    cx.simulate_keystrokes("tab tab enter");
    cx.run_until_parked();
    assert_eq!(depth(&view, cx), 2, "first Delete press only arms");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        depth(&view, cx),
        0,
        "the view closes with its deleted collection"
    );
    assert!(store.0.borrow().all.iter().all(|row| row.id != "rpg"));
}

#[gpui::test]
fn sidebar_reflects_a_collection_created_from_the_library(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    focus(&view, cx, super::super::grid::GRID_ID);
    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    open_new_collection(cx);
    cx.simulate_input("Racing");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(store.0.borrow().created, ["Racing"]);
    let names: Vec<String> = view.read_with(cx, |shell, _| {
        shell
            .collection_rows()
            .iter()
            .map(|row| row.name.clone())
            .collect()
    });
    assert!(
        names.contains(&"Racing".to_owned()),
        "sidebar rows: {names:?}"
    );
}

#[gpui::test]
fn escape_waits_for_a_pending_collection_write(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    store.0.borrow_mut().hold_create = true;
    focus(&view, cx, crate::shell::view::collections::NEW_ID);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    cx.simulate_input("Held");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(depth(&view, cx), 1, "Escape is vetoed while writing");
    store.release_create("held-0".to_owned());
    cx.run_until_parked();
    assert_eq!(depth(&view, cx), 0, "the dialog closes once settled");
    assert_eq!(store.0.borrow().created, ["Held"]);
}

#[gpui::test]
fn escape_cancels_the_new_collection_dialog_without_writing(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    focus(&view, cx, super::super::grid::GRID_ID);
    open_new_collection(cx);
    cx.simulate_input("Unsaved");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(depth(&view, cx), 0);
    assert!(store.0.borrow().created.is_empty());
    assert!(store.0.borrow().writes.is_empty());
    assert_eq!(
        focused(&view, cx),
        Some(FocusId::from(super::super::grid::GRID_ID))
    );

    // The next open starts empty.
    open_new_collection(cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(
        store.0.borrow().created.is_empty(),
        "an empty name is refused"
    );
}

/// Presses the action button of the one visible toast.
fn press_toast_action(view: &Entity<Shell>, cx: &mut VisualTestContext) {
    let pressed = (0..64).any(|n| {
        let id = FocusId::new(format!("toast.{n}.action"));
        view.update_in(cx, |shell, window, cx| shell.focus_control(&id, window, cx))
    });
    assert!(pressed, "no toast action to press");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
}

#[gpui::test]
fn a_failed_description_retry_keeps_the_retry_toast(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    store.0.borrow_mut().fail_descriptions = 2;
    focus(&view, cx, crate::shell::view::collections::NEW_ID);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    cx.simulate_input("Racing");
    cx.simulate_keystrokes("tab");
    cx.simulate_input("Fast cars");
    // Enter submits from the Name field.
    cx.simulate_keystrokes("shift-tab enter");
    cx.run_until_parked();
    assert_eq!(store.0.borrow().created, ["Racing"]);
    let wanted = ("new-0".to_owned(), Some("Fast cars".to_owned()));
    assert_eq!(store.0.borrow().descriptions, std::slice::from_ref(&wanted));

    // The first Retry fails too: the toast comes back with the same description.
    press_toast_action(&view, cx);
    assert_eq!(store.0.borrow().descriptions.len(), 2);
    // The second Retry saves it.
    press_toast_action(&view, cx);
    assert_eq!(
        store.0.borrow().descriptions,
        [wanted.clone(), wanted.clone(), wanted]
    );
}

#[gpui::test]
fn a_superseded_collection_reload_does_not_overwrite_a_newer_one(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    store.0.borrow_mut().hold_lists = true;
    // The older read sees the store before the new collection exists.
    view.update(cx, Shell::reload_collections);
    store.0.borrow_mut().all.push(CollectionSummary {
        id: "late".into(),
        name: "Late".into(),
    });
    view.update(cx, Shell::reload_collections);
    let mut held = std::mem::take(&mut store.0.borrow_mut().held_lists);
    assert_eq!(held.len(), 2);
    // The newer read answers first, then the older one.
    let _ = held.remove(1).send(());
    cx.run_until_parked();
    let _ = held.remove(0).send(());
    cx.run_until_parked();
    let names: Vec<String> = view.read_with(cx, |shell, _| {
        shell
            .collection_rows()
            .iter()
            .map(|row| row.name.clone())
            .collect()
    });
    assert!(
        names.contains(&"Late".to_owned()),
        "sidebar rows: {names:?}"
    );
}

mod assign_input;
mod view;
