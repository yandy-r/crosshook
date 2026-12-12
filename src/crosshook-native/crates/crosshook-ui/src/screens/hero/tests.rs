//! Hero Detail tests (`#[gpui::test]`): the real shell with fake Library and Hero hosts,
//! driven by keystrokes, focus moves and app events.

use std::cell::{Cell, RefCell};
use std::fmt::Write as _;
use std::future::ready;
use std::rc::Rc;
use std::time::Duration;

use crosshook_view_model::hero::{
    HealthLevel, HeroHealth, HeroProfile, HeroTab, Load, StoreMetadata,
};
use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::library::{LibraryViewMode, ProfileCard, RunningSession};
use crosshook_view_model::ServiceError;
use crosshook_widgets::focus::FocusId;
use crosshook_widgets::overlay::DismissOverlayBack;
use crosshook_widgets::theme::Theme;
use gpui::{px, size, Entity, TestAppContext, VisualTestContext};
use tokio::sync::mpsc;

use super::header::{BACK_ID, EDIT_ID, LAUNCH_ID};
use super::placeholder::{owning_issue, OPEN_CLASSIC_ID};
use super::profiles_tab::card_focus_id;
use super::{tab_focus_id, HeroHost, HeroScreen};
use crate::bridge::ClassicTarget;
use crate::bridge::{
    library_intents, stream, EventSource, HeroEffects, HeroPort, LibraryEffects, LibraryPort,
    LocalFuture, UiEvent,
};
use crate::media::{Cover, CoverFailure, CoverKey, CoverSource};
use crate::screens::library::{LibraryHost, LibraryScreen};
use crate::shell::layout::{LayoutLimits, LayoutPrefs};
use crate::shell::route::Route;
use crate::shell::{Shell, ShellHost};

mod a11y;
#[cfg(feature = "test-support")]
mod a11y_tabs;
#[cfg(feature = "test-support")]
mod close_guard;
#[cfg(feature = "test-support")]
mod config_history;
#[cfg(feature = "test-support")]
mod history_tab;
#[cfg(feature = "test-support")]
mod launch_options;
#[cfg(feature = "test-support")]
mod mods;
#[cfg(feature = "test-support")]
mod page;
#[cfg(feature = "test-support")]
mod profile_actions;
#[cfg(feature = "test-support")]
mod profile_navigation;
#[cfg(feature = "test-support")]
mod tab_scroll;
mod version;

const SNAPSHOT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/snapshots/hero_layout.txt"
);
const WIDTHS: [(f32, f32); 2] = [(1280.0, 800.0), (1920.0, 1080.0)];

fn card(name: &str, game: &str, app_id: &str) -> ProfileCard {
    ProfileCard {
        name: name.into(),
        game_name: game.into(),
        steam_app_id: app_id.into(),
        custom_cover_art_path: None,
        custom_portrait_art_path: None,
        is_favorite: false,
        version: None,
    }
}

fn cards() -> Vec<ProfileCard> {
    vec![
        card("alpha", "Alpha Quest", "100"),
        card("beta", "Beta Racer", ""),
        card("alpha-coop", "Alpha Quest", "100"),
    ]
}

#[derive(Default)]
struct Backend {
    profile_cards: Option<Vec<ProfileCard>>,
    favorite_saves: Vec<(String, bool)>,
    profile_loads: Vec<String>,
    trainer_path: String,
    health_loads: Vec<String>,
    metadata_loads: Vec<String>,
    handoffs: Vec<Option<ClassicTarget>>,
}

#[derive(Clone, Default)]
struct Fake(Rc<RefCell<Backend>>);

impl LibraryPort for Fake {
    fn load_profiles(&self) -> LocalFuture<Result<Vec<ProfileCard>, ServiceError>> {
        Box::pin(ready(Ok(self
            .0
            .borrow()
            .profile_cards
            .clone()
            .unwrap_or_else(cards))))
    }
    fn set_favorite(&self, name: String, favorite: bool) -> LocalFuture<Result<(), ServiceError>> {
        self.0.borrow_mut().favorite_saves.push((name, favorite));
        Box::pin(ready(Ok(())))
    }
    fn running_sessions(&self) -> LocalFuture<Result<(Vec<RunningSession>, u64), ServiceError>> {
        Box::pin(ready(Ok((Vec::new(), 0))))
    }
    fn favorites(&self) -> LocalFuture<Result<Vec<String>, ServiceError>> {
        Box::pin(ready(Ok(Vec::new())))
    }
    fn load_view_mode(&self) -> LocalFuture<Result<Option<LibraryViewMode>, ServiceError>> {
        Box::pin(ready(Ok(None)))
    }
    fn save_view_mode(&self, _: LibraryViewMode) -> LocalFuture<Result<(), ServiceError>> {
        Box::pin(ready(Ok(())))
    }
}

impl HeroPort for Fake {
    fn load_profile(&self, name: String) -> LocalFuture<Result<HeroProfile, ServiceError>> {
        self.0.borrow_mut().profile_loads.push(name);
        Box::pin(ready(Ok(HeroProfile {
            game_name: "Alpha Quest".into(),
            art_app_id: "100".into(),
            method: Some(LaunchMethod::ProtonRun),
            game_path: "/games/alpha/alpha.exe".into(),
            trainer_path: self.0.borrow().trainer_path.clone(),
            prefix_path: "/pfx/alpha".into(),
            proton_path: "/proton/GE-Proton".into(),
            pre_launch_hooks: 1,
            ..HeroProfile::default()
        })))
    }
    fn load_health(&self, name: String) -> LocalFuture<Result<HeroHealth, ServiceError>> {
        self.0.borrow_mut().health_loads.push(name);
        Box::pin(ready(Ok(HeroHealth {
            level: HealthLevel::Stale,
            launch_method: "proton_run".into(),
            checked_at: "2026-12-01T00:00:00Z".into(),
            issues: Vec::new(),
            offline: None,
        })))
    }
    fn load_metadata(&self, app_id: String) -> LocalFuture<Result<StoreMetadata, ServiceError>> {
        self.0.borrow_mut().metadata_loads.push(app_id);
        Box::pin(ready(Ok(StoreMetadata {
            available: true,
            name: Some("ALPHA QUEST".into()),
            genres: vec!["Action".into()],
            ..StoreMetadata::default()
        })))
    }
}

#[derive(Clone, Default)]
struct NoArt(Rc<Cell<usize>>);

impl CoverSource for NoArt {
    fn load(&self, _: CoverKey) -> LocalFuture<Result<Cover, CoverFailure>> {
        self.0.set(self.0.get() + 1);
        Box::pin(ready(Err(CoverFailure::Unavailable)))
    }
}

struct Events(mpsc::UnboundedReceiver<UiEvent>);

impl EventSource for Events {
    type Item = UiEvent;

    async fn next(&mut self) -> Option<UiEvent> {
        self.0.recv().await
    }
}

struct Harness {
    backend: Rc<RefCell<Backend>>,
    hero_events: mpsc::UnboundedSender<UiEvent>,
    hero_art: Rc<Cell<usize>>,
}

fn shell_host() -> (ShellHost, Harness) {
    let backend = Rc::new(RefCell::new(Backend::default()));
    let fake = Fake(backend.clone());
    let (_library_tx, library_rx) = mpsc::unbounded_channel();
    let library_rx = Rc::new(Cell::new(Some(library_rx)));
    let (hero_tx, hero_rx) = mpsc::unbounded_channel();
    let hero_rx = Rc::new(Cell::new(Some(hero_rx)));
    let hero_art = NoArt::default();
    let library = LibraryHost {
        runner: LibraryEffects::runner(fake.clone()),
        events: Rc::new(move |cx| {
            let rx = library_rx.take().expect("one library subscription");
            stream(cx, Events(rx), |screen: &mut LibraryScreen, event, cx| {
                for intent in library_intents(event) {
                    screen.send(intent, cx);
                }
            })
        }),
        covers: Rc::new(NoArt::default()),
        favorites_available: true,
        open_detail: None,
        add_game: None,
        crud: None,
        selection: None,
        collections: None,
        auto_load: None,
        steam_import: None,
    };
    let hero = HeroHost {
        runner: HeroEffects::runner(fake),
        events: Rc::new(move |cx| {
            let rx = hero_rx.take().expect("one hero subscription");
            stream(cx, Events(rx), |screen: &mut HeroScreen, event, cx| {
                screen.on_app_event(event, cx);
            })
        }),
        covers: Rc::new(hero_art.clone()),
        known_good: None,
        trainer: None,
        mods: None,
        version: None,
        trainer_clipboard: None,
        dll_chooser: None,
        discover: None,
        launch_options: None,
        history: None,
    };
    let handoffs = backend.clone();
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
        open_classic: Rc::new(move |target, cx, on_error| {
            handoffs.borrow_mut().handoffs.push(target);
            on_error(
                "The Classic UI is not installed next to the native preview.".into(),
                cx,
            );
        }),
        detail: "test".into(),
        library: Some(library),
        hero: Some(hero),
        launch: None,
        settings: None,
        proton_manager: None,
        community: None,
        health: None,
        compatibility: None,
        discover: None,
        host_tools: None,
        install: None,
        onboarding: None,
        instance_unguarded: false,
        nags: None,
        controller_mode: false,
        collections: None,
        pad_layout: crosshook_widgets::icons::PadLayout::Xbox,
    };
    (
        host,
        Harness {
            backend,
            hero_events: hero_tx,
            hero_art: hero_art.0,
        },
    )
}

fn open(cx: &mut TestAppContext) -> (Entity<Shell>, &mut VisualTestContext, Harness) {
    let (host, harness) = shell_host();
    let (view, cx) = open_with_host(cx, host);
    (view, cx, harness)
}

fn open_with_host(
    cx: &mut TestAppContext,
    host: ShellHost,
) -> (Entity<Shell>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        Theme::set_global(Theme::default(), cx);
        crosshook_widgets::focus::bind_keys(cx);
        crosshook_widgets::overlay::bind_keys(cx);
        crosshook_widgets::r#virtual::bind_keys(cx);
        crosshook_widgets::form::bind_keys(cx);
        crate::shell::actions::bind_keys(cx);
        crate::screens::library::bind_keys(cx);
        super::bind_keys(cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| Shell::new(host, window, cx));
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    (view, cx)
}

fn hero(view: &Entity<Shell>, cx: &mut VisualTestContext) -> Entity<HeroScreen> {
    view.read_with(cx, |shell, _| shell.hero().cloned().expect("hero"))
}

fn tab(view: &Entity<Shell>, cx: &mut VisualTestContext) -> Option<HeroTab> {
    hero(view, cx).read_with(cx, |s, _| s.view_model().tab())
}

fn focused(view: &Entity<Shell>, cx: &mut VisualTestContext) -> Option<String> {
    view.read_with(cx, |shell, _| {
        shell.focus().zones().focused().map(ToString::to_string)
    })
}

fn focus(view: &Entity<Shell>, cx: &mut VisualTestContext, id: impl Into<FocusId>) {
    let id = id.into();
    let done = view.update_in(cx, |shell, window, cx| shell.focus_control(&id, window, cx));
    assert!(done, "could not focus {id}");
    cx.run_until_parked();
}

fn settle(cx: &mut VisualTestContext) {
    // Pending focus lands within a few frames.
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update(|window, _| window.refresh());
    }
    cx.run_until_parked();
}

/// Opens the hero for `alpha` from the grid with Enter.
fn enter_alpha(view: &Entity<Shell>, cx: &mut VisualTestContext) {
    focus(view, cx, "library.grid");
    cx.simulate_keystrokes("enter");
    settle(cx);
}

#[gpui::test]
fn enter_opens_overview_and_escape_returns_focus_to_the_card(cx: &mut TestAppContext) {
    let (view, cx, harness) = open(cx);
    enter_alpha(&view, cx);
    assert_eq!(tab(&view, cx), Some(HeroTab::Overview));
    assert_eq!(focused(&view, cx), Some(tab_focus_id(0).to_string()));
    {
        let backend = harness.backend.borrow();
        assert_eq!(backend.profile_loads, ["alpha"]);
        assert_eq!(backend.health_loads, ["alpha"]);
        assert_eq!(backend.metadata_loads, ["100"]);
    }
    let health = hero(&view, cx).read_with(cx, |s, _| {
        s.view_model()
            .health()
            .and_then(Load::ready)
            .map(|h| h.level)
    });
    assert_eq!(health, Some(HealthLevel::Stale));

    cx.simulate_keystrokes("escape");
    settle(cx);
    let open = hero(&view, cx).read_with(cx, |s, _| s.view_model().is_open());
    assert!(!open);
    assert_eq!(focused(&view, cx).as_deref(), Some("library.grid"));
    let selected = view.read_with(cx, |shell, cx| {
        shell
            .library()
            .and_then(|l| l.read(cx).view_model().selected().map(|c| c.name.clone()))
    });
    assert_eq!(selected.as_deref(), Some("alpha"));
}

#[gpui::test]
fn opening_and_leaving_hero_announces_each_page_heading(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx);
    enter_alpha(&view, cx);
    assert_eq!(
        view.read_with(cx, Shell::polite_announcement).as_deref(),
        Some("Alpha Quest")
    );

    cx.simulate_keystrokes("escape");
    settle(cx);
    cx.executor().advance_clock(Duration::from_millis(500));
    settle(cx);
    assert_eq!(
        view.read_with(cx, Shell::polite_announcement).as_deref(),
        Some("Library")
    );
}

#[gpui::test]
fn gamepad_b_and_the_back_button_leave_the_hero(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx);
    enter_alpha(&view, cx);
    cx.dispatch_action(DismissOverlayBack);
    settle(cx);
    assert!(!hero(&view, cx).read_with(cx, |s, _| s.view_model().is_open()));
    assert_eq!(focused(&view, cx).as_deref(), Some("library.grid"));

    enter_alpha(&view, cx);
    focus(&view, cx, BACK_ID);
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert!(!hero(&view, cx).read_with(cx, |s, _| s.view_model().is_open()));
    assert_eq!(focused(&view, cx).as_deref(), Some("library.grid"));
    assert_eq!(view.read_with(cx, |s, _| s.route()), Route::Library);
}

#[gpui::test]
fn ctrl_page_keys_cycle_tabs_and_the_tab_survives_route_switches(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx);
    enter_alpha(&view, cx);
    cx.simulate_keystrokes("ctrl-pagedown ctrl-pagedown");
    settle(cx);
    assert_eq!(tab(&view, cx), Some(HeroTab::LaunchOptions));
    // Focus on the strip follows the selected tab.
    assert_eq!(focused(&view, cx), Some(tab_focus_id(2).to_string()));
    cx.simulate_keystrokes("ctrl-pageup");
    cx.run_until_parked();
    assert_eq!(tab(&view, cx), Some(HeroTab::Profiles));

    // Another route and back: the hero is still open on its tab.
    view.update_in(cx, |shell, window, cx| {
        shell.navigate(Route::Settings, window, cx);
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("alt-left");
    settle(cx);
    assert_eq!(tab(&view, cx), Some(HeroTab::Profiles));

    // Escape leaves the page past its tab entries, back to the Library.
    // Forward reopens the game, and walks its tab entries in order (M3-08).
    cx.simulate_keystrokes("escape");
    settle(cx);
    assert_eq!(tab(&view, cx), None);
    assert_eq!(focused(&view, cx).as_deref(), Some("library.grid"));
    cx.simulate_keystrokes("alt-right");
    settle(cx);
    assert_eq!(tab(&view, cx), Some(HeroTab::Overview));
    cx.simulate_keystrokes("alt-right alt-right alt-right");
    settle(cx);
    assert_eq!(tab(&view, cx), Some(HeroTab::Profiles));
    assert_eq!(
        hero(&view, cx).read_with(cx, |screen, _| screen
            .view_model()
            .game()
            .map(str::to_owned)),
        Some("alpha".into())
    );
}

#[gpui::test]
fn the_profiles_tab_lists_the_game_profiles_and_switches_the_active_one(cx: &mut TestAppContext) {
    let (view, cx, harness) = open(cx);
    enter_alpha(&view, cx);
    focus(&view, cx, EDIT_ID);
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert_eq!(tab(&view, cx), Some(HeroTab::Profiles));
    // `alpha` and `alpha-coop` share the game; `beta` does not.
    focus(&view, cx, card_focus_id(1));
    let missing = view.update_in(cx, |shell, window, cx| {
        shell.focus_control(&card_focus_id(2), window, cx)
    });
    assert!(!missing, "only the game's two profiles are listed");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let active = hero(&view, cx).read_with(cx, |s, _| {
        s.view_model().active_profile().map(str::to_owned)
    });
    assert_eq!(active.as_deref(), Some("alpha-coop"));
    assert_eq!(
        harness.backend.borrow().profile_loads,
        ["alpha", "alpha-coop"]
    );
}

#[gpui::test]
fn placeholders_name_their_issue_and_hand_off_to_classic(cx: &mut TestAppContext) {
    let (view, cx, harness) = open(cx);
    enter_alpha(&view, cx);
    // The arrows along the strip select the next tab (automatic activation).
    focus(&view, cx, tab_focus_id(0));
    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    for ported in [HeroTab::LaunchOptions, HeroTab::Trainer, HeroTab::History] {
        cx.simulate_keystrokes("right");
        cx.run_until_parked();
        assert_eq!(tab(&view, cx), Some(ported));
        assert!(owning_issue(ported).is_none(), "{ported:?} is ported");
        assert!(cx.debug_bounds("hero.placeholder").is_none());
    }
    let compatibility = HeroTab::Compatibility;
    assert!(owning_issue(compatibility).is_some());
    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    assert_eq!(tab(&view, cx), Some(compatibility));
    focus(&view, cx, OPEN_CLASSIC_ID);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        harness.backend.borrow().handoffs.as_slice(),
        [Some(ClassicTarget {
            profile: "alpha".into(),
            tab: compatibility
        })]
    );
    // The failed handoff is reported on the card; the native UI keeps running.
    let error = view.read_with(cx, shell_handoff_error);
    assert!(error.is_some_and(|e| e.contains("Classic UI is not installed")));
}

fn shell_handoff_error(shell: &Shell, cx: &gpui::App) -> Option<String> {
    shell.hero_context(cx).handoff_error.map(|e| e.to_string())
}

#[gpui::test]
fn launch_and_favorite_go_through_the_shell(cx: &mut TestAppContext) {
    let (view, cx, harness) = open(cx);
    enter_alpha(&view, cx);
    focus(&view, cx, LAUNCH_ID);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(tab(&view, cx), Some(HeroTab::LaunchOptions));
    focus(&view, cx, super::header::FAVORITE_ID);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        harness.backend.borrow().favorite_saves,
        [("alpha".to_owned(), true)]
    );
}

#[gpui::test]
fn an_art_change_reloads_hero_art_without_reloading_the_profile(cx: &mut TestAppContext) {
    let (view, cx, harness) = open(cx);
    enter_alpha(&view, cx);
    let art_before = harness.hero_art.get();
    let profile_loads = harness.backend.borrow().profile_loads.len();
    harness
        .hero_events
        .send(UiEvent::GameArtChanged)
        .expect("art event");
    settle(cx);
    assert_eq!(harness.hero_art.get(), art_before + 1);
    assert_eq!(harness.backend.borrow().profile_loads.len(), profile_loads);
}

#[gpui::test]
fn a_profile_change_reloads_only_the_active_profile(cx: &mut TestAppContext) {
    let (view, cx, harness) = open(cx);
    enter_alpha(&view, cx);
    let send = |event| harness.hero_events.send(event).expect("event channel");
    send(UiEvent::ProfilesChanged {
        names: vec!["beta".into()],
        favorite_only: false,
    });
    send(UiEvent::ProfilesChanged {
        names: vec!["alpha".into()],
        favorite_only: true,
    });
    cx.run_until_parked();
    assert_eq!(harness.backend.borrow().profile_loads, ["alpha"]);
    send(UiEvent::ProfilesChanged {
        names: vec!["alpha".into()],
        favorite_only: false,
    });
    cx.run_until_parked();
    assert_eq!(harness.backend.borrow().profile_loads, ["alpha", "alpha"]);
    let _ = view;
}

#[gpui::test]
fn layout_snapshots_at_deck_and_desk_widths(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx);
    enter_alpha(&view, cx);
    let mut text = String::new();
    for (name, t) in [
        ("overview", HeroTab::Overview),
        ("history", HeroTab::History),
    ] {
        hero(&view, cx).update(cx, |s, cx| {
            s.send(crosshook_view_model::hero::HeroIntent::SelectTab(t), cx);
        });
        for (w, h) in WIDTHS {
            cx.simulate_resize(size(px(w), px(h)));
            cx.run_until_parked();
            writeln!(text, "## {name} @ {w}x{h}").expect("write");
            let mut selectors = vec![
                "hero.header".to_owned(),
                "hero.portrait".to_owned(),
                "hero.tabs".to_owned(),
                "hero.panel".to_owned(),
            ];
            selectors.extend((0..6).map(|i| format!("tab:hero.tab.{i}")));
            match t {
                HeroTab::Overview => selectors.extend(
                    [
                        "Runtime",
                        "Active profile",
                        "Launch command",
                        "Trainer hook",
                        "Store metadata",
                        "Health and offline readiness",
                    ]
                    .map(|s| format!("hero.section:{s}")),
                ),
                _ => selectors.extend(
                    ["Recent launches", "Configuration history"]
                        .map(|s| format!("hero.section:{s}")),
                ),
            }
            for selector in selectors {
                let bounds = cx
                    .debug_bounds(Box::leak(selector.clone().into_boxed_str()))
                    .unwrap_or_else(|| panic!("{selector} drawn"));
                writeln!(
                    text,
                    "{selector} {}x{}+{}+{}",
                    f32::from(bounds.size.width).round(),
                    f32::from(bounds.size.height).round(),
                    f32::from(bounds.origin.x).round(),
                    f32::from(bounds.origin.y).round(),
                )
                .expect("write");
            }
        }
    }
    if std::env::var_os("UPDATE_HERO_SNAPSHOTS").is_some() {
        #[allow(clippy::disallowed_methods)] // test driver writes the approved snapshot
        std::fs::write(SNAPSHOT, &text).expect("write snapshot"); // allow: ui-layering snapshot test fixture
    }
    #[allow(clippy::disallowed_methods)] // test driver reads the approved snapshot
    let approved =
        std::fs::read_to_string(SNAPSHOT) // allow: ui-layering snapshot test fixture
            .expect("missing snapshot; run with UPDATE_HERO_SNAPSHOTS=1 and review it");
    assert_eq!(
        text, approved,
        "hero layout changed; review and rerun with UPDATE_HERO_SNAPSHOTS=1"
    );
}

#[gpui::test]
fn keyboard_moves_reveal_controls_below_the_fold_at_deck_size(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx);
    // Reduced motion: the reveal jumps instead of animating.
    cx.update(|_, cx| {
        let options = crosshook_widgets::theme::ThemeOptions {
            reduced_motion: true,
            ..crosshook_widgets::theme::ThemeOptions::default()
        };
        Theme::set_global(Theme::new(options), cx);
    });
    cx.simulate_resize(size(px(1280.), px(800.)));
    enter_alpha(&view, cx);
    let offset = |view: &Entity<Shell>, cx: &mut VisualTestContext| {
        hero(view, cx).read_with(cx, |s, _| f32::from(s.scroll_handle().offset().y))
    };
    assert_eq!(offset(&view, cx), 0.0);
    focus(&view, cx, super::overview::LAUNCH_CTA_ID);
    // Launch, Open runtime, Open profile, Edit launch config, Manage hooks.
    cx.simulate_keystrokes("tab tab tab tab");
    settle(cx);
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some(super::overview::HOOKS_ID)
    );
    assert!(
        offset(&view, cx) < 0.0,
        "the page scrolled to reveal the focused control"
    );
}

#[gpui::test]
fn the_hero_closes_when_its_game_leaves_the_library(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx);
    enter_alpha(&view, cx);
    let library = view.read_with(cx, |shell, _| shell.library().cloned().expect("library"));
    library.update(cx, |screen, cx| {
        screen.send(
            crosshook_view_model::library::LibraryIntent::ProfilesLoaded(Ok(vec![card(
                "beta",
                "Beta Racer",
                "",
            )])),
            cx,
        );
    });
    settle(cx);
    assert!(!hero(&view, cx).read_with(cx, |s, _| s.view_model().is_open()));
}

#[gpui::test]
fn reopening_a_scrolled_hero_reveals_the_focused_tab(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx);
    cx.update(|_, cx| {
        let options = crosshook_widgets::theme::ThemeOptions {
            reduced_motion: true,
            ..crosshook_widgets::theme::ThemeOptions::default()
        };
        Theme::set_global(Theme::new(options), cx);
    });
    cx.simulate_resize(size(px(1280.), px(800.)));
    enter_alpha(&view, cx);
    let scroll = hero(&view, cx).read_with(cx, |s, _| s.scroll_handle().clone());
    scroll.set_offset(gpui::point(px(0.), px(-400.)));
    cx.simulate_keystrokes("escape");
    settle(cx);
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert_eq!(focused(&view, cx), Some(tab_focus_id(0).to_string()));
    assert!(
        f32::from(scroll.offset().y) > -400.0,
        "the tab strip was scrolled back into view"
    );
}
