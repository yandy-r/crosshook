//! Library page tests (`#[gpui::test]`): the real shell with a fake [`LibraryHost`], driven by
//! clicks, typing, keystrokes and app events.

use std::cell::{Cell, RefCell};
use std::future::ready;
use std::rc::Rc;

use crosshook_view_model::library::{
    LibraryFilter, LibraryIntent, LibrarySort, LibraryViewMode, ProfileCard, RunningSession,
    SessionEvent, SessionId, SessionKind,
};
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use crosshook_widgets::focus::FocusId;
use crosshook_widgets::theme::Theme;
use gpui::{px, size, Entity, TestAppContext, VisualTestContext};
use tokio::sync::mpsc;

use super::{DetailTab, LibraryHost, LibraryScreen};
use crate::bridge::{stream, EventSource, LibraryEffects, LibraryPort, LocalFuture, UiEvent};
use crate::media::{Cover, CoverFailure, CoverKey, CoverSource, TextureSize};
use crate::shell::layout::{LayoutLimits, LayoutPrefs};
use crate::shell::{Shell, ShellHost};

pub(super) mod context;
/// The controller's route contract against the real page, on this module's harness.
mod gamepad;
mod instance_warning;
mod navigation;

/// What the fake services saw and answer.
#[derive(Default)]
struct Backend {
    cards: Vec<ProfileCard>,
    favorites: Vec<String>,
    stored_mode: Option<LibraryViewMode>,
    fail_saves: bool,
    profile_loads: usize,
    favorite_reads: usize,
    /// The Library has no health call: any would show up here.
    health_scans: usize,
    snapshots: usize,
    favorite_saves: Vec<(String, bool)>,
    mode_saves: Vec<LibraryViewMode>,
}

#[derive(Clone, Default)]
struct FakePort(Rc<RefCell<Backend>>);

fn fail() -> ServiceError {
    ServiceError::new(
        ServiceErrorKind::Unavailable,
        "metadata store is unavailable",
    )
}

impl LibraryPort for FakePort {
    fn load_profiles(&self) -> LocalFuture<Result<Vec<ProfileCard>, ServiceError>> {
        let mut backend = self.0.borrow_mut();
        backend.profile_loads += 1;
        let cards = backend
            .cards
            .iter()
            .map(|card| ProfileCard {
                is_favorite: backend.favorites.contains(&card.name),
                ..card.clone()
            })
            .collect();
        Box::pin(ready(Ok(cards)))
    }

    fn set_favorite(&self, name: String, favorite: bool) -> LocalFuture<Result<(), ServiceError>> {
        let mut backend = self.0.borrow_mut();
        backend.favorite_saves.push((name.clone(), favorite));
        if backend.fail_saves {
            return Box::pin(ready(Err(fail())));
        }
        backend.favorites.retain(|n| *n != name);
        if favorite {
            backend.favorites.push(name);
        }
        Box::pin(ready(Ok(())))
    }

    fn running_sessions(&self) -> LocalFuture<Result<(Vec<RunningSession>, u64), ServiceError>> {
        self.0.borrow_mut().snapshots += 1;
        Box::pin(ready(Ok((Vec::new(), 0))))
    }

    fn favorites(&self) -> LocalFuture<Result<Vec<String>, ServiceError>> {
        let mut backend = self.0.borrow_mut();
        backend.favorite_reads += 1;
        Box::pin(ready(Ok(backend.favorites.clone())))
    }

    fn load_view_mode(&self) -> LocalFuture<Result<Option<LibraryViewMode>, ServiceError>> {
        Box::pin(ready(Ok(self.0.borrow().stored_mode)))
    }

    fn save_view_mode(&self, mode: LibraryViewMode) -> LocalFuture<Result<(), ServiceError>> {
        let mut backend = self.0.borrow_mut();
        backend.mode_saves.push(mode);
        if backend.fail_saves {
            return Box::pin(ready(Err(fail())));
        }
        backend.stored_mode = Some(mode);
        Box::pin(ready(Ok(())))
    }
}

/// No art: every tile shows its initials; the counter observes invalidation.
#[derive(Clone, Default)]
struct NoArt(Rc<Cell<usize>>);

impl CoverSource for NoArt {
    fn load(&self, _: CoverKey) -> LocalFuture<Result<Cover, CoverFailure>> {
        self.0.set(self.0.get() + 1);
        Box::pin(ready(Err(CoverFailure::Unavailable)))
    }
}

/// App events a test sends by hand.
struct Events(mpsc::UnboundedReceiver<UiEvent>);

impl EventSource for Events {
    type Item = UiEvent;

    async fn next(&mut self) -> Option<UiEvent> {
        self.0.recv().await
    }
}

struct Harness {
    backend: Rc<RefCell<Backend>>,
    events: mpsc::UnboundedSender<UiEvent>,
    details: Rc<RefCell<Vec<(String, DetailTab)>>>,
    art: Rc<Cell<usize>>,
}

fn card(name: &str, game: &str, app_id: &str) -> ProfileCard {
    ProfileCard {
        name: name.into(),
        game_name: game.into(),
        steam_app_id: app_id.into(),
        custom_cover_art_path: None,
        is_favorite: false,
    }
}

#[test]
fn custom_cover_art_wins_at_the_library_call_site() {
    let mut card = card("alpha", "Alpha Quest", "100");
    card.custom_cover_art_path = Some(" /media/custom.webp ".into());
    let key = super::card::cover_key(&card, TextureSize::new(20, 20)).expect("art key");
    assert_eq!(key.app_id, "100");
    assert_eq!(key.custom_path.as_deref(), Some("/media/custom.webp"));
    assert_eq!(
        key.kind,
        crosshook_view_model::profile::editor::ArtKind::Cover
    );
}

fn library_backend() -> Backend {
    Backend {
        cards: vec![
            card("alpha", "Alpha Quest", "100"),
            card("beta", "Beta Racer", ""),
            card("gamma", "", "0"),
        ],
        ..Backend::default()
    }
}

fn shell_host(backend: Backend, favorites_available: bool) -> (ShellHost, Harness) {
    let backend = Rc::new(RefCell::new(backend));
    let (events, receiver) = mpsc::unbounded_channel();
    let receiver = Rc::new(Cell::new(Some(receiver)));
    let details = Rc::new(RefCell::new(Vec::new()));
    let art = NoArt::default();
    let opened = details.clone();
    let library = LibraryHost {
        runner: LibraryEffects::runner(FakePort(backend.clone())),
        events: Rc::new(move |cx| {
            let receiver = receiver.take().expect("one subscription");
            stream(
                cx,
                Events(receiver),
                |screen: &mut LibraryScreen, event, cx| {
                    screen.on_app_event(event, cx);
                },
            )
        }),
        covers: Rc::new(art.clone()),
        favorites_available,
        open_detail: Some(Rc::new(move |name, tab, _, _| {
            opened.borrow_mut().push((name.to_owned(), tab));
        })),
        launch: None,
        crud: None,
        selection: None,
    };
    let host = ShellHost {
        prefs: LayoutPrefs {
            sidebar_collapsed: false,
            inspector_width: 320,
            console_drawer_height: 280,
        },
        limits: LayoutLimits {
            inspector_width: (240, 640),
            console_drawer_height: (120, 800),
        },
        persist: Rc::new(|_| {}),
        open_classic: Rc::new(|_, _, _| panic!("the Library is ported")),
        detail: "test".into(),
        library: Some(library),
        hero: None,
        launch: None,
        instance_unguarded: false,
        controller_mode: false,
        pad_layout: crosshook_widgets::icons::PadLayout::Xbox,
    };
    (
        host,
        Harness {
            backend,
            events,
            details,
            art: art.0,
        },
    )
}

fn open(
    cx: &mut TestAppContext,
    backend: Backend,
    favorites_available: bool,
) -> (Entity<Shell>, &mut VisualTestContext, Harness) {
    let (host, harness) = shell_host(backend, favorites_available);
    let (view, cx) = open_host(cx, host);
    (view, cx, harness)
}

fn open_host(cx: &mut TestAppContext, host: ShellHost) -> (Entity<Shell>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        Theme::set_global(Theme::default(), cx);
        crosshook_widgets::focus::bind_keys(cx);
        crosshook_widgets::overlay::bind_keys(cx);
        crosshook_widgets::r#virtual::bind_keys(cx);
        crate::shell::actions::bind_keys(cx);
        super::bind_keys(cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| Shell::new(host, window, cx));
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    (view, cx)
}

fn screen(view: &Entity<Shell>, cx: &mut VisualTestContext) -> Entity<LibraryScreen> {
    view.read_with(cx, |shell, _| shell.library().cloned().expect("library"))
}

fn visible(view: &Entity<Shell>, cx: &mut VisualTestContext) -> Vec<String> {
    let screen = screen(view, cx);
    screen.read_with(cx, |s, _| {
        s.view_model().visible_names().map(str::to_owned).collect()
    })
}

fn focus(view: &Entity<Shell>, cx: &mut VisualTestContext, id: &'static str) {
    let id = FocusId::from(id);
    let done = view.update_in(cx, |shell, window, cx| shell.focus_control(&id, window, cx));
    assert!(done, "could not focus {id}");
    cx.run_until_parked();
}

fn send(view: &Entity<Shell>, cx: &mut VisualTestContext, intent: LibraryIntent) {
    let screen = screen(view, cx);
    screen.update(cx, |s, cx| s.send(intent, cx));
    cx.run_until_parked();
}

#[gpui::test]
fn mounts_with_one_load_one_snapshot_and_the_grid(cx: &mut TestAppContext) {
    let (view, cx, harness) = open(cx, library_backend(), true);
    assert_eq!(visible(&view, cx), ["alpha", "beta", "gamma"]);
    let backend = harness.backend.borrow();
    assert_eq!(backend.profile_loads, 1);
    assert_eq!(
        backend.snapshots, 1,
        "one snapshot at mount, then events only"
    );
    let mode = screen(&view, cx).read_with(cx, |s, _| s.view_model().view_mode());
    assert_eq!(mode, LibraryViewMode::Grid, "absent key yields grid");
}

#[gpui::test]
fn typing_in_search_filters_in_memory_on_each_keystroke(cx: &mut TestAppContext) {
    let (view, cx, harness) = open(cx, library_backend(), true);
    focus(&view, cx, super::toolbar::SEARCH_ID);
    cx.simulate_input("RAC");
    cx.run_until_parked();
    assert_eq!(visible(&view, cx), ["beta"], "game name, case-folded");
    cx.simulate_keystrokes("backspace backspace backspace");
    cx.run_until_parked();
    assert_eq!(visible(&view, cx).len(), 3);
    assert_eq!(
        harness.backend.borrow().profile_loads,
        1,
        "no service call per key"
    );
}

#[gpui::test]
fn chips_switch_sort_and_filter(cx: &mut TestAppContext) {
    let backend = Backend {
        favorites: vec!["gamma".into()],
        ..library_backend()
    };
    let (view, cx, _) = open(cx, backend, true);
    focus(&view, cx, "library.sort.name");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    // "gamma" sorts by its name (no game name) among "Alpha Quest" and "Beta Racer".
    assert_eq!(visible(&view, cx), ["alpha", "beta", "gamma"]);
    focus(&view, cx, "library.filter.favorites");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(visible(&view, cx), ["gamma"]);
    focus(&view, cx, "library.filter.installed");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(visible(&view, cx), ["alpha"], "app id non-empty and not 0");
}

#[gpui::test]
fn currently_playing_follows_session_events_without_polling(cx: &mut TestAppContext) {
    let (view, cx, harness) = open(cx, library_backend(), true);
    let started = |id: &str, name: &str, seq| {
        UiEvent::Session(SessionEvent::Started {
            session_id: SessionId::new(id),
            profile_name: Some(name.into()),
            kind: SessionKind::Game,
            seq,
        })
    };
    harness.events.send(started("s1", "beta", 1)).expect("send");
    cx.run_until_parked();
    let count = |view: &Entity<Shell>, cx: &mut VisualTestContext| {
        screen(view, cx).read_with(cx, |s, _| s.view_model().currently_playing_count())
    };
    assert_eq!(count(&view, cx), 1);
    send(
        &view,
        cx,
        LibraryIntent::SetFilter(LibraryFilter::CurrentlyRunning),
    );
    assert_eq!(visible(&view, cx), ["beta"]);
    harness
        .events
        .send(UiEvent::Session(SessionEvent::Exited {
            session_id: SessionId::new("s1"),
            seq: 2,
        }))
        .expect("send");
    cx.run_until_parked();
    assert_eq!(count(&view, cx), 0);
    assert!(visible(&view, cx).is_empty());
    assert_eq!(harness.backend.borrow().snapshots, 1, "no snapshot polling");
}

#[gpui::test]
fn an_art_change_reloads_library_art_without_rereading_profiles(cx: &mut TestAppContext) {
    let (_view, cx, harness) = open(cx, library_backend(), true);
    let art_before = harness.art.get();
    let profile_loads = harness.backend.borrow().profile_loads;
    harness
        .events
        .send(UiEvent::GameArtChanged)
        .expect("art event");
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert_eq!(harness.art.get(), art_before + 1);
    assert_eq!(harness.backend.borrow().profile_loads, profile_loads);
}

#[gpui::test]
fn favorite_toggle_is_immediate_and_its_event_skips_reload_and_health(cx: &mut TestAppContext) {
    let (view, cx, harness) = open(cx, library_backend(), true);
    focus(&view, cx, super::grid::GRID_ID);
    // The cursor starts on the first card.
    let shown = screen(&view, cx).update(cx, |s, cx| {
        s.send(LibraryIntent::ToggleFavorite("alpha".into()), cx);
        s.view_model().visible_at(0).is_some_and(|c| c.is_favorite)
    });
    assert!(shown, "flipped in the same update, before the save runs");
    cx.run_until_parked();
    // F on the focused card toggles it back.
    cx.simulate_keystrokes("f");
    cx.run_until_parked();
    // The backend's `favorite_toggled` event re-reads the favorites only.
    harness
        .events
        .send(UiEvent::ProfilesChanged {
            names: vec!["alpha".into()],
            favorite_only: true,
        })
        .expect("send");
    cx.run_until_parked();
    let backend = harness.backend.borrow();
    assert_eq!(
        backend.favorite_saves,
        [("alpha".to_owned(), true), ("alpha".to_owned(), false)]
    );
    assert_eq!(backend.profile_loads, 1, "no full reload");
    assert_eq!(backend.favorite_reads, 1);
    assert_eq!(backend.health_scans, 0);
}

#[gpui::test]
fn a_failed_favorite_save_rolls_back_and_toasts(cx: &mut TestAppContext) {
    let backend = Backend {
        fail_saves: true,
        ..library_backend()
    };
    let (view, cx, _) = open(cx, backend, true);
    send(&view, cx, LibraryIntent::ToggleFavorite("beta".into()));
    let (favorite, seen) = screen(&view, cx).read_with(cx, |s, _| {
        (
            s.view_model().visible_at(1).is_some_and(|c| c.is_favorite),
            s.notices_seen,
        )
    });
    assert!(!favorite, "rolled back");
    assert_eq!(seen, 1, "shown as a toast");
}

#[gpui::test]
fn without_metadata_the_favorites_controls_are_inert(cx: &mut TestAppContext) {
    let (view, cx, harness) = open(cx, library_backend(), false);
    send(&view, cx, LibraryIntent::ToggleFavorite("alpha".into()));
    send(
        &view,
        cx,
        LibraryIntent::SetFilter(LibraryFilter::Favorites),
    );
    let filter = screen(&view, cx).read_with(cx, |s, _| s.view_model().filter());
    assert_eq!(filter, LibraryFilter::All);
    assert!(harness.backend.borrow().favorite_saves.is_empty());
    let focusable = view.update_in(cx, |shell, window, cx| {
        shell.focus_control(&FocusId::from("library.filter.favorites"), window, cx)
    });
    assert!(!focusable, "the Favorites chip is disabled");
}

#[gpui::test]
fn view_mode_toggles_persists_and_is_restored_on_the_next_start(cx: &mut TestAppContext) {
    let (view, cx, harness) = open(cx, library_backend(), true);
    focus(&view, cx, "library.view.list");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let mode = screen(&view, cx).read_with(cx, |s, _| s.view_model().view_mode());
    assert_eq!(mode, LibraryViewMode::List);
    assert_eq!(harness.backend.borrow().mode_saves, [LibraryViewMode::List]);
    // The list draws and takes focus.
    focus(&view, cx, super::list::LIST_ID);

    // A new screen over the same store starts in list mode.
    let stored = harness.backend.borrow().stored_mode;
    let restarted = Backend {
        stored_mode: stored,
        ..library_backend()
    };
    let mut next = cx.cx.clone();
    let (view, cx, _) = open(&mut next, restarted, true);
    let mode = screen(&view, cx).read_with(cx, |s, _| s.view_model().view_mode());
    assert_eq!(mode, LibraryViewMode::List);
}

#[gpui::test]
fn enter_opens_hero_detail_and_the_cursor_selects(cx: &mut TestAppContext) {
    let (view, cx, harness) = open(cx, library_backend(), true);
    focus(&view, cx, super::grid::GRID_ID);
    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    let selected =
        screen(&view, cx).read_with(cx, |s, _| s.view_model().selected().map(|c| c.name.clone()));
    assert_eq!(selected.as_deref(), Some("beta"));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        *harness.details.borrow(),
        [("beta".to_owned(), DetailTab::Overview)]
    );
}

#[gpui::test]
fn empty_library_and_no_matches_are_different_states(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx, Backend::default(), true);
    let empty = screen(&view, cx).read_with(cx, |s, _| s.view_model().has_no_profiles());
    assert!(empty);
    let mut next = cx.cx.clone();
    let (view, cx, _) = open(&mut next, library_backend(), true);
    send(&view, cx, LibraryIntent::SetQuery("zzz".into()));
    let (len, empty) = screen(&view, cx).read_with(cx, |s, _| {
        (
            s.view_model().visible_len(),
            s.view_model().has_no_profiles(),
        )
    });
    assert_eq!((len, empty), (0, false));
}

fn library_filter(view: &Entity<Shell>, cx: &mut VisualTestContext) -> LibraryFilter {
    screen(view, cx).read_with(cx, |s, _| s.view_model().filter())
}

#[gpui::test]
fn sidebar_favorites_activates_the_filter_chip_and_back_restores_all(cx: &mut TestAppContext) {
    let backend = Backend {
        favorites: vec!["gamma".into()],
        ..library_backend()
    };
    let (view, cx, _) = open(cx, backend, true);
    assert_eq!(visible(&view, cx), ["alpha", "beta", "gamma"]);
    focus(&view, cx, "nav.favorites");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(library_filter(&view, cx), LibraryFilter::Favorites);
    assert_eq!(visible(&view, cx), ["gamma"]);
    assert!(view.read_with(cx, |shell, _| shell.can_go_back()));
    // Re-selecting the active quick filter adds no history entry.
    let back_len = view.read_with(cx, |shell, _| shell.history().back_len());
    focus(&view, cx, "nav.favorites");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        view.read_with(cx, |shell, _| shell.history().back_len()),
        back_len
    );
    view.update_in(cx, Shell::go_back);
    cx.run_until_parked();
    assert_eq!(library_filter(&view, cx), LibraryFilter::All);
    assert_eq!(visible(&view, cx), ["alpha", "beta", "gamma"]);
    view.update_in(cx, Shell::go_forward);
    cx.run_until_parked();
    assert_eq!(library_filter(&view, cx), LibraryFilter::Favorites);
    assert_eq!(visible(&view, cx), ["gamma"]);
}

#[gpui::test]
fn sidebar_currently_playing_activates_the_running_filter(cx: &mut TestAppContext) {
    let (view, cx, harness) = open(cx, library_backend(), true);
    harness
        .events
        .send(UiEvent::Session(SessionEvent::Started {
            session_id: SessionId::new("s1"),
            profile_name: Some("beta".into()),
            kind: SessionKind::Game,
            seq: 1,
        }))
        .expect("send");
    cx.run_until_parked();
    focus(&view, cx, "nav.currently-playing");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(library_filter(&view, cx), LibraryFilter::CurrentlyRunning);
    assert_eq!(visible(&view, cx), ["beta"]);
    assert_eq!(harness.backend.borrow().snapshots, 1, "no snapshot polling");
    view.update_in(cx, Shell::go_back);
    cx.run_until_parked();
    assert_eq!(library_filter(&view, cx), LibraryFilter::All);
    assert_eq!(visible(&view, cx), ["alpha", "beta", "gamma"]);
}

#[gpui::test]
fn sidebar_quick_filter_from_another_route_returns_there_on_back(cx: &mut TestAppContext) {
    let backend = Backend {
        favorites: vec!["gamma".into()],
        ..library_backend()
    };
    let (view, cx, _) = open(cx, backend, true);
    view.update_in(cx, |shell, window, cx| {
        shell.navigate(crate::shell::Route::Settings, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(
        view.read_with(cx, |shell, _| shell.route()),
        crate::shell::Route::Settings
    );
    focus(&view, cx, "nav.favorites");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        view.read_with(cx, |shell, _| shell.route()),
        crate::shell::Route::Library
    );
    assert_eq!(library_filter(&view, cx), LibraryFilter::Favorites);
    assert_eq!(visible(&view, cx), ["gamma"]);
    view.update_in(cx, Shell::go_back);
    cx.run_until_parked();
    assert_eq!(
        view.read_with(cx, |shell, _| shell.route()),
        crate::shell::Route::Settings
    );
}

#[gpui::test]
fn a_toolbar_filter_is_the_back_target_of_a_quick_filter(cx: &mut TestAppContext) {
    let backend = Backend {
        favorites: vec!["gamma".into()],
        ..library_backend()
    };
    let (view, cx, _) = open(cx, backend, true);
    // Toolbar path: no history entry of its own.
    send(
        &view,
        cx,
        LibraryIntent::SetFilter(LibraryFilter::Favorites),
    );
    assert_eq!(visible(&view, cx), ["gamma"]);
    focus(&view, cx, "nav.currently-playing");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(library_filter(&view, cx), LibraryFilter::CurrentlyRunning);
    view.update_in(cx, Shell::go_back);
    cx.run_until_parked();
    assert_eq!(
        library_filter(&view, cx),
        LibraryFilter::Favorites,
        "Back returns to the toolbar filter, not to All"
    );
    assert_eq!(visible(&view, cx), ["gamma"]);
}

#[gpui::test]
fn sidebar_favorites_is_inert_without_metadata(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx, library_backend(), false);
    let focusable = view.update_in(cx, |shell, window, cx| {
        shell.focus_control(&FocusId::from("nav.favorites"), window, cx)
    });
    assert!(!focusable, "the sidebar Favorites filter is disabled");
    assert_eq!(library_filter(&view, cx), LibraryFilter::All);
}

#[gpui::test]
fn the_cursor_follows_the_selection_when_the_list_changes(cx: &mut TestAppContext) {
    let backend = Backend {
        cards: vec![card("one", "Zeta", ""), card("two", "Alpha", "")],
        ..Backend::default()
    };
    let (view, cx, harness) = open(cx, backend, true);
    focus(&view, cx, super::grid::GRID_ID);
    // The cursor starts on "one"; select it, then sort by name: it moves to index 1.
    cx.simulate_keystrokes("right left");
    cx.run_until_parked();
    send(&view, cx, LibraryIntent::SetSort(LibrarySort::Name));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        *harness.details.borrow(),
        [("one".to_owned(), DetailTab::Overview)],
        "Enter acts on the selected card, not on its old index"
    );
}
