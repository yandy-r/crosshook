//! Library effects on a headless gpui app: the optimistic favorite toggle and
//! the app-event mapping.

use std::cell::{Cell, RefCell};
use std::future::ready;
use std::rc::Rc;

use crosshook_view_model::library::{
    LibraryIntent, LibraryViewModel, ProfileCard, RunningSession, SessionEvent,
};
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use gpui::{AppContext as _, Entity, TestAppContext};

use super::{library_intents, LibraryEffects, LibraryPort};
use crate::bridge::call::LocalFuture;
use crate::bridge::effects::{dispatch, EffectRunner};
use crate::bridge::events::UiEvent;

/// A port answering from memory; `fail_saves` injects a save error.
#[derive(Clone, Default)]
struct FakePort {
    fail_saves: bool,
    saves: Rc<RefCell<Vec<(String, bool)>>>,
    snapshots: Rc<Cell<usize>>,
}

impl LibraryPort for FakePort {
    fn load_profiles(&self) -> LocalFuture<Result<Vec<ProfileCard>, ServiceError>> {
        Box::pin(ready(Ok(vec![ProfileCard {
            name: "alpha".into(),
            game_name: "Alpha".into(),
            steam_app_id: String::new(),
            is_favorite: false,
        }])))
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
    let error = screen.read_with(cx, |screen, _| screen.library.load_error().cloned());
    assert_eq!(
        error.map(|error| error.kind),
        Some(ServiceErrorKind::Unavailable)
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
    assert!(library_intents(UiEvent::StartupJobFinished(
        crate::bridge::startup_report::StartupJob::Health
    ))
    .is_empty());
}
