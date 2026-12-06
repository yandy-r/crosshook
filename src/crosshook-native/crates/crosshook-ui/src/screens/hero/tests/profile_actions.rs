//! The Hero Profiles tab's actions bar (YAN-2782): the exchange actions and the favorite
//! toggle run from Hero Detail, for the profile open in the mounted editor.

use std::path::PathBuf;

use crosshook_view_model::file_dialog::{SaveMode, TypedPath};
use crosshook_view_model::profile::exchange::LegacyReview;
use gpui::App;

use super::profile_navigation::{edit, open_editor_with};
use super::*;
use crate::bridge::{PickedFile, ProfileExchangePort};
use crate::platform::dialogs::{
    FileDialogRequest, FileDialogs, PickOutcome, RecentList, TypedPathError,
};
use crate::platform::links::LinkOpenError;
use crate::screens::profiles::workspace::{FavoriteState, ProfileWorkspaceView};

thread_local! {
    /// Profiles the fake exchange marked known-good, on this test's thread.
    static KNOWN_GOOD: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Records known-good marks; no other exchange call is expected.
struct Exchange;

impl ProfileExchangePort for Exchange {
    fn metadata_available(&self) -> bool {
        true
    }

    fn preview_legacy(&self, _: PickedFile) -> LocalFuture<Result<LegacyReview, ServiceError>> {
        unreachable!("no legacy import in these tests")
    }

    fn import_legacy(&self, _: PickedFile, _: u64) -> LocalFuture<Result<String, ServiceError>> {
        unreachable!("no legacy import in these tests")
    }

    fn export_toml(
        &self,
        _: String,
        _: PickedFile,
        _: SaveMode,
    ) -> LocalFuture<Result<(), ServiceError>> {
        unreachable!("no export in these tests")
    }

    fn export_community(
        &self,
        _: String,
        _: PickedFile,
        _: SaveMode,
    ) -> LocalFuture<Result<(), ServiceError>> {
        unreachable!("no export in these tests")
    }

    fn mark_known_good(&self, profile: String) -> LocalFuture<Result<(), ServiceError>> {
        KNOWN_GOOD.with_borrow_mut(|marked| marked.push(profile));
        Box::pin(ready(Ok(())))
    }

    fn open_folder(&self, _: PathBuf, _: &mut App) -> LocalFuture<Result<(), LinkOpenError>> {
        unreachable!("no export in these tests")
    }
}

/// No dialog opens in these tests.
struct NoDialogs;

impl FileDialogs for NoDialogs {
    fn pick(&self, _: FileDialogRequest, _: &mut App) -> LocalFuture<PickOutcome> {
        unreachable!("no file dialog in these tests")
    }

    fn resolve_typed(
        &self,
        _: FileDialogRequest,
        _: String,
    ) -> LocalFuture<Result<TypedPath, TypedPathError>> {
        unreachable!("no file dialog in these tests")
    }

    fn remember(&self, _: RecentList, _: Vec<PathBuf>) {}
}

fn attach_exchange(view: &mut ProfileWorkspaceView, cx: &mut gpui::Context<ProfileWorkspaceView>) {
    view.attach_exchange(Exchange, Rc::new(NoDialogs), cx);
}

fn workspace(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> Entity<ProfileWorkspaceView> {
    hero(shell, cx).read_with(cx, |hero, _| {
        hero.profile_workspace()
            .cloned()
            .expect("workspace mounted")
    })
}

#[gpui::test]
fn the_hero_actions_bar_offers_every_exchange_action(cx: &mut TestAppContext) {
    KNOWN_GOOD.with_borrow_mut(Vec::clear);
    let (shell, _, _, cx) = open_editor_with(cx, attach_exchange, |_| {});
    for action in [
        "export-toml",
        "export-community",
        "mark-known-good",
        "import-legacy",
    ] {
        focus(&shell, cx, format!("profile-workspace.{action}"));
    }

    focus(&shell, cx, "profile-workspace.mark-known-good");
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert_eq!(KNOWN_GOOD.with_borrow(Clone::clone), ["alpha"]);
}

#[gpui::test]
fn the_hero_favorite_toggle_follows_the_library_and_the_open_profile(cx: &mut TestAppContext) {
    let (shell, editor, backend, cx) = open_editor_with(cx, attach_exchange, |_| {});
    let workspace = workspace(&shell, cx);
    let state = |cx: &mut VisualTestContext| workspace.read_with(cx, |view, _| view.favorite());
    assert_eq!(
        state(cx),
        Some(FavoriteState {
            is_favorite: false,
            available: true,
        })
    );

    focus(&shell, cx, "profile-workspace.favorite");
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert_eq!(
        backend.library().borrow().favorite_saves,
        [("alpha".to_owned(), true)]
    );
    assert_eq!(state(cx).map(|state| state.is_favorite), Some(true));

    // Switching cards shows the newly open profile's own flag.
    focus(&shell, cx, card_focus_id(1));
    cx.simulate_keystrokes("enter");
    settle(cx);
    editor.read_with(cx, |editor, _| {
        assert_eq!(editor.editor().saved_name(), Some("alpha-coop"));
    });
    assert_eq!(state(cx).map(|state| state.is_favorite), Some(false));
}

#[gpui::test]
fn the_header_known_good_writes_the_editor_draft_first(cx: &mut TestAppContext) {
    KNOWN_GOOD.with_borrow_mut(Vec::clear);
    let (shell, editor, backend, cx) = open_editor_with(cx, attach_exchange, |host| {
        host.hero.as_mut().unwrap().known_good = Some(Rc::new(Exchange));
    });
    edit(&editor, "tagged", cx);
    focus(&shell, cx, super::super::header::KNOWN_GOOD_ID);
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert!(
        KNOWN_GOOD.with_borrow(Vec::is_empty),
        "the tag waits for the pending edit"
    );
    backend.answer("tagged", true, cx);
    assert_eq!(KNOWN_GOOD.with_borrow(Clone::clone), ["alpha"]);
}

#[gpui::test]
fn the_header_known_good_waits_for_a_running_autosave(cx: &mut TestAppContext) {
    KNOWN_GOOD.with_borrow_mut(Vec::clear);
    let (shell, editor, backend, cx) = open_editor_with(cx, attach_exchange, |host| {
        host.hero.as_mut().unwrap().known_good = Some(Rc::new(Exchange));
    });
    edit(&editor, "in flight", cx);
    // The debounce fires and the write is held open by the test.
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(350));
    cx.run_until_parked();
    focus(&shell, cx, super::super::header::KNOWN_GOOD_ID);
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert!(KNOWN_GOOD.with_borrow(Vec::is_empty));
    backend.answer("in flight", true, cx);
    assert_eq!(KNOWN_GOOD.with_borrow(Clone::clone), ["alpha"]);
}

/// YAN-2805: cancelling Delete Profile from Hero's Profiles tab returns focus to Delete, also
/// when the launcher check keeps Delete disabled (busy) for some frames before the dialog opens.
#[gpui::test]
fn cancelling_delete_returns_focus_to_the_hero_delete_button(cx: &mut TestAppContext) {
    const DELETE: &str = "profile-workspace.delete";
    let (shell, _, backend, cx) = open_editor_with(cx, |_, _| {}, |_| {});
    let depth = |cx: &mut VisualTestContext| shell.read_with(cx, |s, cx| s.overlays().depth(cx));
    for key in ["escape", "enter"] {
        focus(&shell, cx, DELETE);
        cx.simulate_keystrokes("enter");
        settle(cx);
        // The workspace is busy while it checks for an exported launcher.
        cx.update(|window, _| window.refresh());
        settle(cx);
        assert_eq!(focused(&shell, cx).as_deref(), Some(DELETE), "busy Delete");
        backend.answer_launcher(cx);
        assert_eq!(depth(cx), 1, "Delete Profile is open");
        // Escape dismisses; Enter presses Cancel, which the confirmation focuses first.
        cx.simulate_keystrokes(key);
        settle(cx);
        assert_eq!(depth(cx), 0);
        assert_eq!(focused(&shell, cx).as_deref(), Some(DELETE), "after {key}");
    }
}
