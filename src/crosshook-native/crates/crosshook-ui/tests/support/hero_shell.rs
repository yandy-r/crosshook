//! Hero Detail over deterministic data for the pixel snapshots: the real
//! shell and Hero Detail with the Library rails fixture, a fixed hero summary
//! and health, and the fake launch runner. Nothing is read from a store or
//! the host.

use std::future::ready;
use std::rc::Rc;
use std::sync::Arc;

use crosshook_ui::bridge::{HeroPort, LocalFuture};
use crosshook_ui::media::{ContentHash, Cover, CoverFailure, CoverKey, CoverSource};
use crosshook_ui::shell::{Shell, ShellHost};
use crosshook_ui::theme::backdrop::BackdropCache;
use crosshook_view_model::hero::{
    HealthLevel, HeroHealth, HeroIntent, HeroProfile, HeroTab, StoreMetadata,
};
use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::library::LibraryIntent;
use crosshook_view_model::profile::editor::ArtKind;
use crosshook_view_model::ServiceError;
use gpui::{
    point, px, size, AnyWindowHandle, AppContext as _, Bounds, HeadlessAppContext, RenderImage,
    WindowBounds, WindowOptions,
};
use gpui_kit::test::TestWindowExt as _;
use image::{Frame, Rgba, RgbaImage};

use super::fake_launch;
use super::library_rails;

/// Opens the shell on Hero Detail's Overview tab for "alpha".
pub(super) fn open(
    cx: &mut HeadlessAppContext,
    viewport: (u32, u32),
) -> anyhow::Result<AnyWindowHandle> {
    open_on_tab(cx, viewport, HeroTab::Overview, host(None))
}

/// The same with the profile's custom background art behind the header.
pub(super) fn open_with_background(
    cx: &mut HeadlessAppContext,
    viewport: (u32, u32),
) -> anyhow::Result<AnyWindowHandle> {
    let backdrop = BackdropCache::for_simulator(cx.background_executor().clone());
    open_on_tab(cx, viewport, HeroTab::Overview, host(Some(backdrop)))
}

/// Opens the shell on Hero Detail's Launch options tab for "alpha".
pub(super) fn open_launch_options(
    cx: &mut HeadlessAppContext,
    viewport: (u32, u32),
) -> anyhow::Result<AnyWindowHandle> {
    open_on_tab(cx, viewport, HeroTab::LaunchOptions, host(None))
}

fn open_on_tab(
    cx: &mut HeadlessAppContext,
    (width, height): (u32, u32),
    tab: HeroTab,
    host: ShellHost,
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
            cx.new(|cx| Shell::new(host, window, cx))
        })
    })?;
    let library = cx.update(|cx| shell.read(cx).library().clone());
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

/// The hosts; with a `backdrop` cache the profile has background art.
fn host(backdrop: Option<BackdropCache>) -> ShellHost {
    let mut library = library_rails::library_host();
    // The shell fills the detail callback because a hero host is given.
    library.open_detail = None;
    ShellHost {
        limits: crosshook_ui::bridge::layout_limits(),
        library,
        hero: Some(crosshook_ui::screens::hero::HeroHost {
            runner: crosshook_ui::bridge::HeroEffects::runner(FixedHero {
                background_art: backdrop.is_some(),
            }),
            events: Rc::new(|_| gpui::Task::ready(())),
            covers: Rc::new(PaintedBackground),
            backdrop,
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
        ..library_rails::host()
    }
}

/// The summary, health and store metadata of "alpha", as the services would
/// answer for a healthy saved game.
struct FixedHero {
    background_art: bool,
}

/// A colourful scene with bright and dark areas for a custom background file;
/// every other art is missing.
struct PaintedBackground;

impl CoverSource for PaintedBackground {
    fn load(&self, key: CoverKey) -> LocalFuture<Result<Cover, CoverFailure>> {
        if key.custom_path.is_none() || key.kind != ArtKind::Background {
            return Box::pin(ready(Err(CoverFailure::Unavailable)));
        }
        let (width, height) = (key.size.width(), key.size.height());
        // Integer arithmetic only, so every host paints the same pixels.
        let scene = RgbaImage::from_fn(width, height, |x, y| {
            let sun = (i64::from(x) - i64::from(width) * 3 / 4).pow(2)
                + (i64::from(y) - i64::from(height) / 3).pow(2)
                < (i64::from(height) / 5).pow(2);
            let hill = y > height / 2 + (x % 256).abs_diff(128) / 2;
            let (r, g, b) = if sun {
                (255, 244, 214)
            } else if hill {
                (18, 60 + 60 * x / width, 52)
            } else {
                (90 + 150 * x / width, 90, 200 - 120 * y / height)
            };
            // gpui textures are BGRA.
            Rgba([b as u8, g as u8, r as u8, 255])
        });
        Box::pin(ready(Ok(Cover {
            image: Arc::new(RenderImage::new([Frame::new(scene)])),
            colour: None,
            hash: ContentHash::of(b"painted background"),
            bytes: key.size.bytes(),
        })))
    }
}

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
            custom_background_art_path: if self.background_art {
                "/home/gamer/Pictures/alpha-quest.png".into()
            } else {
                String::new()
            },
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
