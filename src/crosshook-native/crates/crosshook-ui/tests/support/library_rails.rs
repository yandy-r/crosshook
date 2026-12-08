//! Deterministic profile and history fixture for the real Library shell's pixel snapshots.

use chrono::Datelike;
use std::{future::ready, rc::Rc};

use crosshook_ui::{
    bridge::{EffectRunner, LocalFuture},
    media::{Cover, CoverFailure, CoverKey, CoverSource},
    screens::library::LibraryHost,
    shell::{
        layout::{LayoutLimits, LayoutPrefs},
        Shell, ShellHost,
    },
};
use crosshook_view_model::{
    hero::{HealthLevel, HeroHealth, HeroProfile},
    library::{
        selection::{Details, Effect, History, Intent, LaunchRow, Readiness, Selection},
        LibraryEffect, LibraryIntent, LibraryViewMode, LibraryViewModel, ProfileCard,
    },
};
use gpui::{
    point, px, size, AnyWindowHandle, App, AppContext as _, Bounds, Task, WindowBounds,
    WindowOptions,
};

pub(super) fn open(cx: &mut App, viewport: (u32, u32)) -> anyhow::Result<AnyWindowHandle> {
    open_in(cx, viewport, LibraryViewMode::Grid)
}

/// [`open`] with the Library in `mode` (the list for its own snapshot).
pub(super) fn open_in(
    cx: &mut App,
    (width, height): (u32, u32),
    mode: LibraryViewMode,
) -> anyhow::Result<AnyWindowHandle> {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(0.), px(0.)),
            size: size(px(width as f32), px(height as f32)),
        })),
        ..Default::default()
    };
    let (window, _) = gpui_kit::open_window(options, cx, |window, cx| {
        let shell = cx.new(|cx| Shell::new(host(), window, cx));
        let library = shell.read(cx).library().unwrap().clone();
        library.update(cx, |screen, cx| {
            if mode != LibraryViewMode::Grid {
                screen.send(LibraryIntent::SetViewMode(mode), cx);
            }
            screen.send(LibraryIntent::Select(Some("alpha".into())), cx);
        });
        shell
    })?;
    Ok(window)
}

/// The Library-only host of the Library scenarios: no Hero Detail or launch
/// host, so the console is the plain drawer.
fn host() -> ShellHost {
    ShellHost {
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
        open_classic: Rc::new(|_, _, _| {}),
        detail: "Test renderer".into(),
        library: Some(library_host()),
        hero: None,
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
    }
}

/// The Library page over the fixture cards, rails and selection of this
/// module, without a detail callback (the shell fills it when given a hero
/// host). The menu's Launch opens Hero Detail on its Launch options tab
/// (#865), as Classic's does, so the page needs no launch callback.
pub(super) fn library_host() -> LibraryHost {
    LibraryHost {
        runner: Rc::new(Fixture),
        events: Rc::new(|_| Task::ready(())),
        covers: Rc::new(Fixture),
        favorites_available: true,
        open_detail: None,
        add_game: None,
        crud: None,
        selection: Some(Rc::new(Fixture)),
        collections: None,
        auto_load: None,
        steam_import: None,
    }
}

pub(super) struct Fixture;

impl CoverSource for Fixture {
    fn load(&self, _: CoverKey) -> LocalFuture<Result<Cover, CoverFailure>> {
        Box::pin(ready(Err(CoverFailure::Unavailable)))
    }
}

impl EffectRunner<LibraryViewModel> for Fixture {
    fn run(&self, effect: LibraryEffect) -> LocalFuture<Option<LibraryIntent>> {
        let answer = match effect {
            LibraryEffect::LoadProfiles => Some(LibraryIntent::ProfilesLoaded(Ok([
                ("alpha", "Alpha Quest", true),
                ("beta", "Beta Racer", false),
                ("gamma", "Gamma Rally", true),
            ]
            .into_iter()
            .map(|(name, game, is_favorite)| ProfileCard {
                name: name.into(),
                game_name: game.into(),
                steam_app_id: String::new(),
                custom_cover_art_path: None,
                custom_portrait_art_path: None,
                is_favorite,
                version: None,
            })
            .collect()))),
            LibraryEffect::RequestRunningSessions { token } => {
                Some(LibraryIntent::RunningSnapshot {
                    token,
                    seq: 0,
                    sessions: vec![],
                })
            }
            _ => None,
        };
        Box::pin(ready(answer))
    }
}

impl EffectRunner<Selection> for Fixture {
    fn run(&self, effect: Effect) -> LocalFuture<Option<Intent>> {
        let answer = match effect {
            Effect::LoadReadiness => Intent::ReadinessLoaded(Ok(Readiness {
                total: 8,
                critical_failures: 0,
                warnings: 1,
            })),
            Effect::LoadDetails { token, .. } => Intent::DetailsLoaded(
                token,
                Box::new(Details {
                    profile: Ok(HeroProfile {
                        prefix_path: "~/.local/share/Steam/steamapps/compatdata/123/pfx".into(),
                        proton_path: "GE-Proton".into(),
                        ..Default::default()
                    }),
                    health: Ok(HeroHealth {
                        level: HealthLevel::Healthy,
                        launch_method: "Steam".into(),
                        checked_at: String::new(),
                        issues: Vec::new(),
                        offline: None,
                    }),
                }),
            ),
            Effect::LoadHistory { token, .. } => {
                let date = chrono::NaiveDate::from_ymd_opt(2026, 3, 9).unwrap();
                let rows = [9, 9, 9, 8, 6, 5, 5]
                    .into_iter()
                    .map(|day| LaunchRow {
                        started: format!("03/{day:02}/26 08:30"),
                        finished: Some(format!("03/{day:02}/26 09:10")),
                        local_date: date.with_day(day),
                        status: "succeeded".into(),
                        method: "Steam".into(),
                    })
                    .collect();
                Intent::HistoryLoaded(token, Ok(History::new(date, rows)))
            }
        };
        Box::pin(ready(Some(answer)))
    }
}
