//! Hero Detail over deterministic data for the pixel snapshots: the real
//! shell and Hero Detail with the Library rails fixture, a fixed hero summary
//! and health, and the fake launch runner. Nothing is read from a store or
//! the host.

use std::future::ready;
use std::rc::Rc;

use crosshook_ui::bridge::{HeroPort, LocalFuture};
use crosshook_ui::shell::{LayoutPrefs, Shell, ShellHost};
use crosshook_view_model::hero::{
    HealthLevel, HeroHealth, HeroIntent, HeroProfile, HeroTab, StoreMetadata,
};
use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::library::LibraryIntent;
use crosshook_view_model::ServiceError;
use gpui::{
    point, px, size, AnyWindowHandle, AppContext as _, Bounds, HeadlessAppContext, WindowBounds,
    WindowOptions,
};
use gpui_kit::test::TestWindowExt as _;

use super::fake_launch;
use super::library_rails::{self, Fixture};

/// Opens the shell on Hero Detail's Overview tab for "alpha".
pub(super) fn open(
    cx: &mut HeadlessAppContext,
    viewport: (u32, u32),
) -> anyhow::Result<AnyWindowHandle> {
    open_on_tab(cx, viewport, HeroTab::Overview)
}

/// Opens the shell on Hero Detail's Launch options tab for "alpha".
pub(super) fn open_launch_options(
    cx: &mut HeadlessAppContext,
    viewport: (u32, u32),
) -> anyhow::Result<AnyWindowHandle> {
    open_on_tab(cx, viewport, HeroTab::LaunchOptions)
}

fn open_on_tab(
    cx: &mut HeadlessAppContext,
    (width, height): (u32, u32),
    tab: HeroTab,
) -> anyhow::Result<AnyWindowHandle> {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(0.), px(0.)),
            size: size(px(width as f32), px(height as f32)),
        })),
        ..Default::default()
    };
    let (window, shell) = cx.update(|cx| {
        gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| Shell::new(host(), window, cx))
        })
    })?;
    let library = cx.update(|cx| shell.read(cx).library().expect("the Library page").clone());
    // Let the cards load and draw, so the grid is on screen to take the click.
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| window.render_frame(cx))?;
    cx.run_until_parked();
    // The grid takes focus with a click; the selection keeps the cursor on
    // "alpha"; Enter opens Hero Detail on the Overview tab.
    cx.update_window(window, |_, window, cx| {
        window.click("library.grid", cx);
        library.update(cx, |screen, cx| {
            screen.send(LibraryIntent::Select(Some("alpha".into())), cx);
        });
        window.press("enter", cx);
    })?;
    cx.run_until_parked();
    if tab != HeroTab::Overview {
        let hero = cx.update(|cx| {
            shell
                .read(cx)
                .hero()
                .expect("the Hero Detail screen")
                .clone()
        });
        hero.update(cx, |screen, cx| {
            screen.send(HeroIntent::SelectTab(tab), cx);
        });
        cx.run_until_parked();
        if tab == HeroTab::LaunchOptions {
            // The headless window takes no keyboard focus, so instead of
            // entering the tab (the gpui tests cover the focus) the page
            // scrolls to its end, where the sub-tab strip and the first
            // sub-tab's body are drawn (M3-08).
            cx.update_window(window, |_, window, cx| window.render_frame(cx))?;
            cx.update(|cx| hero.read(cx).scroll_handle().scroll_to_bottom());
            cx.update_window(window, |_, window, cx| window.render_frame(cx))?;
            cx.run_until_parked();
        }
    }
    Ok(window)
}

fn host() -> ShellHost {
    let mut library = library_rails::library_host();
    // The shell fills the detail callback because a hero host is given.
    library.open_detail = None;
    ShellHost {
        prefs: LayoutPrefs {
            sidebar_collapsed: false,
            inspector_width: 320,
            console_drawer_height: 280,
        },
        limits: crosshook_ui::bridge::layout_limits(),
        persist: Rc::new(|_| {}),
        open_classic: Rc::new(|_, _, _| {}),
        detail: "Test renderer".into(),
        library: Some(library),
        hero: Some(crosshook_ui::screens::hero::HeroHost {
            runner: crosshook_ui::bridge::HeroEffects::runner(FixedHero),
            events: Rc::new(|_| gpui::Task::ready(())),
            covers: Rc::new(Fixture),
            known_good: None,
            trainer: None,
            mods: None,
            version: None,
            trainer_clipboard: None,
            dll_chooser: None,
            discover: None,
            launch_options: Some(super::fixed_launch_options::host()),
            history: None,
        }),
        launch: Some(fake_launch::launch_host(
            &fake_launch::FakeLaunch::default(),
            Rc::new(crosshook_ui::platform::clipboard::MemoryClipboard::default()),
        )),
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

/// The summary, health and store metadata of "alpha", as the services would
/// answer for a healthy saved game.
struct FixedHero;

impl HeroPort for FixedHero {
    fn load_profile(&self, _: String) -> LocalFuture<Result<HeroProfile, ServiceError>> {
        Box::pin(ready(Ok(HeroProfile {
            game_name: "Alpha Quest".into(),
            art_app_id: "1245620".into(),
            method: Some(LaunchMethod::ProtonRun),
            game_path: "/home/gamer/Games/Alpha Quest/AlphaQuest.exe".into(),
            trainer_path: "/home/gamer/Trainers/AlphaQuest/trainer.exe".into(),
            prefix_path: "/home/gamer/.local/share/Steam/steamapps/compatdata/1245620/pfx".into(),
            proton_path: "/home/gamer/.local/share/Steam/compatibilitytools.d/GE-Proton10-4".into(),
            ..Default::default()
        })))
    }

    fn load_health(&self, _: String) -> LocalFuture<Result<HeroHealth, ServiceError>> {
        Box::pin(ready(Ok(HeroHealth {
            level: HealthLevel::Healthy,
            launch_method: "proton_run".into(),
            checked_at: "Today at 08:30".into(),
            issues: Vec::new(),
            offline: None,
        })))
    }

    fn load_metadata(&self, _: String) -> LocalFuture<Result<StoreMetadata, ServiceError>> {
        Box::pin(ready(Ok(StoreMetadata {
            available: true,
            stale: false,
            name: Some("Alpha Quest".into()),
            description: Some("A deterministic quest for pixel snapshots.".into()),
            genres: vec!["Action".into(), "Adventure".into()],
        })))
    }
}
