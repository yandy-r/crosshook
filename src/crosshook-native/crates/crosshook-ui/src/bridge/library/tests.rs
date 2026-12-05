//! Library effects on a headless gpui app: the optimistic favorite toggle and
//! the app-event mapping.

use std::cell::{Cell, RefCell};
use std::future::ready;
use std::rc::Rc;

use crosshook_view_model::library::{
    LibraryIntent, LibraryNotice, LibraryViewMode, LibraryViewModel, ProfileCard, RunningSession,
    SessionEvent,
};
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use gpui::{AppContext as _, Entity, TestAppContext};

use super::{library_intents, LibraryEffects, LibraryPort};
use crate::bridge::call::LocalFuture;
use crate::bridge::effects::{dispatch, EffectRunner};
use crate::bridge::events::UiEvent;

type LoadReply = tokio::sync::oneshot::Sender<Result<Vec<ProfileCard>, ServiceError>>;

/// A port answering from memory; `fail_saves` injects a save error, and with
/// `deferred_loads` each load waits until the test answers it.
#[derive(Clone, Default)]
struct FakePort {
    fail_saves: bool,
    deferred_loads: Option<Rc<RefCell<Vec<LoadReply>>>>,
    saves: Rc<RefCell<Vec<(String, bool)>>>,
    snapshots: Rc<Cell<usize>>,
    favorite_reads: Rc<Cell<usize>>,
    stored_mode: Option<LibraryViewMode>,
    mode_saves: Rc<RefCell<Vec<LibraryViewMode>>>,
    deferred_favorites: Option<Rc<RefCell<Vec<FavoritesReply>>>>,
}

type FavoritesReply = tokio::sync::oneshot::Sender<Result<Vec<String>, ServiceError>>;

impl LibraryPort for FakePort {
    fn load_profiles(&self) -> LocalFuture<Result<Vec<ProfileCard>, ServiceError>> {
        if let Some(pending) = &self.deferred_loads {
            let (reply, answer) = tokio::sync::oneshot::channel();
            pending.borrow_mut().push(reply);
            return Box::pin(async move { answer.await.expect("answered") });
        }
        Box::pin(ready(Ok(vec![card("alpha")])))
    }

    fn set_favorite(&self, name: String, favorite: bool) -> LocalFuture<Result<(), ServiceError>> {
        self.saves.borrow_mut().push((name, favorite));
        let result = if self.fail_saves {
            Err(ServiceError::new(
                ServiceErrorKind::Unavailable,
                "metadata store is unavailable",
            ))
        } else {
            Ok(())
        };
        Box::pin(ready(result))
    }

    fn running_sessions(&self) -> LocalFuture<Result<(Vec<RunningSession>, u64), ServiceError>> {
        self.snapshots.set(self.snapshots.get() + 1);
        Box::pin(ready(Ok((Vec::new(), 0))))
    }

    fn favorites(&self) -> LocalFuture<Result<Vec<String>, ServiceError>> {
        self.favorite_reads.set(self.favorite_reads.get() + 1);
        if let Some(pending) = &self.deferred_favorites {
            let (reply, answer) = tokio::sync::oneshot::channel();
            pending.borrow_mut().push(reply);
            return Box::pin(async move { answer.await.expect("answered") });
        }
        Box::pin(ready(Ok(vec!["alpha".to_owned()])))
    }

    fn load_view_mode(&self) -> LocalFuture<Result<Option<LibraryViewMode>, ServiceError>> {
        Box::pin(ready(Ok(self.stored_mode)))
    }

    fn save_view_mode(&self, mode: LibraryViewMode) -> LocalFuture<Result<(), ServiceError>> {
        self.mode_saves.borrow_mut().push(mode);
        let result = if self.fail_saves {
            Err(ServiceError::new(
                ServiceErrorKind::Io,
                "read-only file system",
            ))
        } else {
            Ok(())
        };
        Box::pin(ready(result))
    }
}

fn card(name: &str) -> ProfileCard {
    ProfileCard {
        name: name.into(),
        game_name: name.into(),
        steam_app_id: String::new(),
        custom_cover_art_path: None,
        custom_portrait_art_path: None,
        is_favorite: false,
        version: None,
    }
}

struct Screen {
    library: LibraryViewModel,
    runner: Rc<dyn EffectRunner<LibraryViewModel>>,
}

fn library(screen: &mut Screen) -> &mut LibraryViewModel {
    &mut screen.library
}

fn screen(port: FakePort, cx: &mut TestAppContext) -> Entity<Screen> {
    let screen = cx.new(|_| Screen {
        library: LibraryViewModel::default(),
        runner: LibraryEffects::runner(port),
    });
    send(&screen, LibraryIntent::Refresh, cx);
    screen
}

fn send(screen: &Entity<Screen>, intent: LibraryIntent, cx: &mut TestAppContext) {
    screen.update(cx, |screen, cx| {
        let runner = screen.runner.clone();
        dispatch(screen, intent, library, &runner, cx);
    });
    cx.run_until_parked();
}

fn alpha_is_favorite(screen: &Entity<Screen>, cx: &mut TestAppContext) -> bool {
    screen.read_with(cx, |screen, _| {
        screen
            .library
            .visible()
            .find(|card| card.name == "alpha")
            .expect("alpha loaded")
            .is_favorite
    })
}

#[gpui::test]
fn favorite_toggle_shows_in_the_same_frame_and_reverts_on_error(cx: &mut TestAppContext) {
    let port = FakePort {
        fail_saves: true,
        ..FakePort::default()
    };
    let saves = port.saves.clone();
    let screen = screen(port, cx);
    assert!(!alpha_is_favorite(&screen, cx));

    // The flip happens inside the update that handles the click, before the
    // save runs: the next frame already shows it.
    let shown = screen.update(cx, |screen, cx| {
        let runner = screen.runner.clone();
        dispatch(
            screen,
            LibraryIntent::ToggleFavorite("alpha".into()),
            library,
            &runner,
            cx,
        );
        screen.library.visible().next().expect("card").is_favorite
    });
    assert!(shown, "optimistic flip in the same update");

    cx.run_until_parked();
    assert!(!alpha_is_favorite(&screen, cx), "reverted after the error");
    let notice = screen.read_with(cx, |screen, _| {
        screen
            .library
            .notices_after(0)
            .map(|(_, n)| n.clone())
            .last()
    });
    assert!(
        matches!(
            notice,
            Some(LibraryNotice::FavoriteNotSaved { ref name, ref error })
                if name == "alpha" && error.kind == ServiceErrorKind::Unavailable
        ),
        "{notice:?}"
    );
    assert_eq!(*saves.borrow(), [("alpha".to_owned(), true)]);
}

#[gpui::test]
fn a_confirmed_favorite_stays(cx: &mut TestAppContext) {
    let screen = screen(FakePort::default(), cx);
    send(&screen, LibraryIntent::ToggleFavorite("alpha".into()), cx);
    assert!(alpha_is_favorite(&screen, cx));
    let error = screen.read_with(cx, |screen, _| screen.library.load_error().cloned());
    assert_eq!(error, None);
}

#[gpui::test]
fn resync_refetches_the_running_snapshot(cx: &mut TestAppContext) {
    let port = FakePort::default();
    let snapshots = port.snapshots.clone();
    let screen = screen(port, cx);
    send(&screen, LibraryIntent::Start, cx);
    assert_eq!(snapshots.get(), 1);
    for intent in library_intents(UiEvent::Resync) {
        send(&screen, intent, cx);
    }
    assert_eq!(snapshots.get(), 2, "Resync asks for a new snapshot");
}

/// Two reloads in flight (e.g. a delete then a rename): the older answer
/// arriving last must not overwrite the newer list.
#[gpui::test]
fn an_older_profile_load_never_overwrites_a_newer_one(cx: &mut TestAppContext) {
    let pending = Rc::new(RefCell::new(Vec::new()));
    let screen = screen(
        FakePort {
            deferred_loads: Some(pending.clone()),
            ..FakePort::default()
        },
        cx,
    );
    send(&screen, LibraryIntent::Refresh, cx);
    let (older, newer) = {
        let mut pending = pending.borrow_mut();
        assert_eq!(pending.len(), 2, "both loads in flight");
        let newer = pending.pop().expect("newer");
        (pending.pop().expect("older"), newer)
    };
    let _ = newer.send(Ok(vec![card("renamed")]));
    cx.run_until_parked();
    let _ = older.send(Ok(vec![card("deleted")]));
    cx.run_until_parked();
    let names = screen.read_with(cx, |screen, _| {
        screen
            .library
            .visible_names()
            .map(str::to_owned)
            .collect::<Vec<_>>()
    });
    assert_eq!(names, ["renamed"]);
}

#[test]
fn app_events_map_to_library_intents() {
    assert_eq!(
        library_intents(UiEvent::Resync),
        [
            LibraryIntent::Refresh,
            LibraryIntent::Session(SessionEvent::Resync)
        ]
    );
    assert_eq!(
        library_intents(UiEvent::ProfilesChanged {
            names: Vec::new(),
            favorite_only: false
        }),
        [LibraryIntent::Refresh]
    );
    assert_eq!(
        library_intents(UiEvent::ProfilesChanged {
            names: vec!["alpha".into()],
            favorite_only: true
        }),
        [LibraryIntent::RefreshFavorites],
        "a favorite toggle re-reads favorites only"
    );
    assert!(library_intents(UiEvent::StartupJobFinished(
        crate::bridge::startup_report::StartupJob::Health
    ))
    .is_empty());
    assert!(
        library_intents(UiEvent::GameArtChanged).is_empty(),
        "art invalidation does not re-read profile TOML"
    );
    let exited = SessionEvent::Exited {
        session_id: crosshook_view_model::library::SessionId::new("s1".to_owned()),
        seq: 2,
    };
    assert_eq!(
        library_intents(UiEvent::GameExited {
            event: exited.clone(),
            profile: "alpha".into(),
        }),
        [
            LibraryIntent::Session(exited.clone()),
            LibraryIntent::Refresh
        ],
        "a game exit records a version snapshot: the badges reload"
    );
    assert_eq!(
        library_intents(UiEvent::Session(exited.clone())),
        [LibraryIntent::Session(exited), LibraryIntent::Refresh],
        "so does a trainer exit"
    );
    let started = SessionEvent::Started {
        session_id: crosshook_view_model::library::SessionId::new("s2".to_owned()),
        profile_name: Some("alpha".into()),
        kind: crosshook_view_model::library::SessionKind::Trainer,
        seq: 3,
    };
    assert_eq!(
        library_intents(UiEvent::Session(started.clone())),
        [LibraryIntent::Session(started)],
        "a start records nothing"
    );
}

#[gpui::test]
fn a_favorite_change_event_rereads_only_the_favorites(cx: &mut TestAppContext) {
    let port = FakePort::default();
    let reads = port.favorite_reads.clone();
    let screen = screen(port, cx);
    for intent in library_intents(UiEvent::ProfilesChanged {
        names: vec!["alpha".into()],
        favorite_only: true,
    }) {
        send(&screen, intent, cx);
    }
    assert_eq!(reads.get(), 1);
    assert!(
        alpha_is_favorite(&screen, cx),
        "applied from the favorites list"
    );
}

#[gpui::test]
fn the_stored_view_mode_loads_and_a_failed_save_keeps_the_pick(cx: &mut TestAppContext) {
    let port = FakePort {
        stored_mode: Some(LibraryViewMode::List),
        fail_saves: true,
        ..FakePort::default()
    };
    let saves = port.mode_saves.clone();
    let screen = screen(port, cx);
    send(&screen, LibraryIntent::LoadViewMode, cx);
    let mode = screen.read_with(cx, |screen, _| screen.library.view_mode());
    assert_eq!(mode, LibraryViewMode::List);

    send(
        &screen,
        LibraryIntent::SetViewMode(LibraryViewMode::Grid),
        cx,
    );
    let (mode, notices) = screen.read_with(cx, |screen, _| {
        (
            screen.library.view_mode(),
            screen.library.notices_after(0).count(),
        )
    });
    assert_eq!(mode, LibraryViewMode::Grid, "kept for the session");
    assert_eq!(notices, 1, "the failure is reported");
    assert_eq!(*saves.borrow(), [LibraryViewMode::Grid]);
}

/// Two favorite refreshes in flight (favorite, then unfavorite): the older
/// answer arriving last must not overwrite the newer one.
#[gpui::test]
fn an_older_favorites_read_never_overwrites_a_newer_one(cx: &mut TestAppContext) {
    let pending = Rc::new(RefCell::new(Vec::new()));
    let screen = screen(
        FakePort {
            deferred_favorites: Some(pending.clone()),
            ..FakePort::default()
        },
        cx,
    );
    send(&screen, LibraryIntent::RefreshFavorites, cx);
    send(&screen, LibraryIntent::RefreshFavorites, cx);
    let (older, newer) = {
        let mut pending = pending.borrow_mut();
        let newer = pending.pop().expect("newer");
        (pending.pop().expect("older"), newer)
    };
    let _ = newer.send(Ok(Vec::new()));
    cx.run_until_parked();
    let _ = older.send(Ok(vec!["alpha".to_owned()]));
    cx.run_until_parked();
    assert!(
        !alpha_is_favorite(&screen, cx),
        "the stale read was dropped"
    );
}
