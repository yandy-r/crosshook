//! The card menu's Add to collection (YAN-2722), driven through the real shell with a fake
//! collections port: membership toggles, New collection…, focus return, grid and list.

use crosshook_view_model::library::collections::CollectionSummary;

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
}

#[derive(Clone, Default)]
struct FakeCollections(Rc<RefCell<Store>>);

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
        let id = format!("new-{}", store.created.len());
        store.created.push(name.clone());
        store.all.push(CollectionSummary {
            id: id.clone(),
            name,
        });
        Box::pin(ready(Ok(id)))
    }
}

fn open_with_collections(
    cx: &mut TestAppContext,
) -> (Entity<Shell>, &mut VisualTestContext, FakeCollections) {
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
    let (mut host, _harness) = shell_host(library_backend(), true);
    host.library.as_mut().expect("library").collections = Some(Rc::new(store.clone()));
    let (view, cx) = open_host(cx, host);
    cx.simulate_resize(size(px(1920.), px(1080.)));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    (view, cx, store)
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
