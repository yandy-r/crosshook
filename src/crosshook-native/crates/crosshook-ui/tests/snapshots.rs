//! Offscreen pixel checks. Tests use a child process because Vulkan driver
//! selection is process-wide and must happen before gpui initializes.

// Test driver: fixture files, child processes and snapshot I/O on test threads,
// never a UI thread.
#![allow(clippy::disallowed_methods)]

// The pixel snapshots need only the host builder; the core-loop suite drives
// the whole runner (its event constructors and call log).
#[allow(dead_code)]
#[path = "support/fake_launch.rs"]
mod fake_launch;
#[path = "support/fixed_launch_options.rs"]
mod fixed_launch_options;
#[path = "support/hero_shell.rs"]
mod hero_shell;
#[path = "support/library_rails.rs"]
mod library_rails;
#[path = "support/m3_install.rs"]
mod m3_install;
#[path = "support/m3_nags.rs"]
mod m3_nags;
#[path = "support/m3_onboarding.rs"]
mod m3_onboarding;
#[path = "support/m3_prefix_deps.rs"]
mod m3_prefix_deps;
#[path = "support/m3_proton_manager.rs"]
mod m3_proton_manager;
#[path = "support/m3_settings.rs"]
mod m3_settings;
#[path = "support/m3_shell.rs"]
mod m3_shell;
#[path = "support/pixels.rs"]
mod pixels;
mod support;

use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
};

use anyhow::{bail, ensure, Result};
use crosshook_ui::testing::{fixture_app, fixture_editor, initialize, open_root_at};
use crosshook_view_model::{
    install::InstallTab, onboarding::OnboardingStage, settings::SettingsSection,
};
use crosshook_widgets::{
    icons::IconAssets,
    theme::{fonts, Contrast, ThemeOptions},
};
use gpui::{AnyWindowHandle, HeadlessAppContext};
use support::{ExampleData, Route};

const WORKER: &str = "CROSSHOOK_SNAPSHOT_WORKER";
const CONTRAST_WORKER: &str = "CROSSHOOK_CONTRAST_SNAPSHOT_WORKER";

#[test]
fn approved_pixels() -> Result<()> {
    if env::var_os(WORKER).is_some() {
        return compare_cases(Contrast::Standard);
    }
    run_worker("approved_pixels", WORKER)
}

#[test]
fn approved_high_contrast_pixels() -> Result<()> {
    if env::var_os(CONTRAST_WORKER).is_some() {
        return compare_cases(Contrast::High);
    }
    run_worker("approved_high_contrast_pixels", CONTRAST_WORKER)
}

/// Runs `test` again in a child process on lavapipe alone, with no display
/// server and a fixed time zone and locale (Proton Manager and Settings
/// format dates through them).
fn run_worker(test: &str, worker: &str) -> Result<()> {
    let icd = lavapipe_manifest()?;
    let runtime = tempfile::tempdir()?;
    let status = Command::new(env::current_exe()?)
        .args(["--exact", test, "--nocapture"])
        .env(worker, "1")
        .env("VK_DRIVER_FILES", icd)
        .env_remove("VK_ICD_FILENAMES")
        .env_remove("VK_ADD_DRIVER_FILES")
        // The gpui wgpu instance exposes Vulkan and GL. Disable EGL so Vulkan
        // is the sole available backend and lavapipe is its only driver.
        .env("__EGL_VENDOR_LIBRARY_FILENAMES", "/dev/null")
        .env("XDG_RUNTIME_DIR", runtime.path())
        .env("TZ", "UTC")
        .env("LC_ALL", "C.UTF-8")
        .env("LANG", "C.UTF-8")
        .env_remove("LC_TIME")
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("WAYLAND_SOCKET")
        .env_remove("XDG_ACTIVATION_TOKEN")
        .env_remove("ZED_DEVICE_ID")
        .env_remove("SEED")
        .env_remove("GAMESCOPE_WAYLAND_DISPLAY")
        .status()?;
    ensure!(
        status.success(),
        "{test}: offscreen snapshot worker exited with {status}"
    );
    Ok(())
}

fn lavapipe_manifest() -> Result<PathBuf> {
    if let Some(path) = env::var_os("CROSSHOOK_LAVAPIPE_ICD") {
        let path = PathBuf::from(path);
        ensure!(
            path.is_file(),
            "invalid lavapipe manifest: {}",
            path.display()
        );
        return Ok(path);
    }
    let dir = Path::new("/usr/share/vulkan/icd.d");
    for file in [
        "lvp_icd.json",
        "lvp_icd.x86_64.json",
        "lvp_icd.aarch64.json",
    ] {
        let path = dir.join(file);
        if path.is_file() {
            return Ok(path);
        }
    }
    bail!("lavapipe manifest missing; install mesa-vulkan-drivers or set CROSSHOOK_LAVAPIPE_ICD");
}

/// The viewport in logical pixels, as `open_root_at` takes it.
fn logical((width, height): (u32, u32)) -> (f32, f32) {
    (width as f32, height as f32)
}

/// What a scenario opens.
#[derive(Clone, Copy)]
enum Scenario {
    /// The example pages of `tests/support`.
    Example(Route),
    /// The real shell on the Library, over the rails fixture.
    Rails,
    /// The same in the list view.
    RailsList,
    /// The real shell on Hero Detail over deterministic data.
    Hero,
    /// The same with background art behind the header (YAN-3406).
    HeroBackground,
    /// The real shell on Hero Detail's Launch options tab.
    HeroLaunchOptions,
    /// The profile editor over its fixture profile.
    Editor,
    /// Install & Run on one of its tabs (M3-03).
    Install(InstallTab),
    /// Hero Detail's Profiles tab with the prefix dependency panel asking for
    /// a Windows-version repair (M3-04).
    PrefixDeps,
    /// Proton Manager's installed tools and catalog (M3-05).
    ProtonManager,
    /// A Settings section (M3-06, M3-09, M3-10).
    Settings(SettingsSection),
    /// The onboarding wizard on one stage (M3-07).
    Onboarding(OnboardingStage),
    /// Host Tools with the nag stack and platform banners (M3-10, M3-12).
    NagBanners,
}

/// One capture: its approved file name, what it opens, and its viewport in
/// device pixels (the window scale factor is fixed at 1).
struct Case {
    name: String,
    scenario: Scenario,
    viewport: (u32, u32),
}

impl Case {
    fn new(name: impl Into<String>, scenario: Scenario, viewport: (u32, u32)) -> Self {
        Self {
            name: name.into(),
            scenario,
            viewport,
        }
    }
}

/// The M3 configure-and-operate surfaces (YAN-3038), each captured at the
/// Steam Deck and 1440p viewports in both contrasts.
const M3_SURFACES: &[(&str, Scenario)] = &[
    ("install", Scenario::Install(InstallTab::Install)),
    ("install-update", Scenario::Install(InstallTab::Update)),
    (
        "install-run-executable",
        Scenario::Install(InstallTab::RunExecutable),
    ),
    ("prefix-deps-repair", Scenario::PrefixDeps),
    ("proton-manager", Scenario::ProtonManager),
    (
        "settings-storage-health",
        Scenario::Settings(SettingsSection::StorageHealth),
    ),
    (
        "settings-diagnostic-export",
        Scenario::Settings(SettingsSection::DiagnosticExport),
    ),
    (
        "settings-advanced-umu",
        Scenario::Settings(SettingsSection::Advanced),
    ),
    (
        "onboarding-trainer",
        Scenario::Onboarding(OnboardingStage::Trainer),
    ),
    (
        "onboarding-review",
        Scenario::Onboarding(OnboardingStage::Review),
    ),
    ("nags-platform-banners", Scenario::NagBanners),
];

/// The viewports every M3 surface is captured at.
const M3_VIEWPORTS: &[(u32, u32)] = &[(1280, 800), (2560, 1440)];

/// The cases of one contrast.
fn cases(contrast: Contrast) -> Vec<Case> {
    let mut cases = match contrast {
        // Every core-loop screen at the Steam Deck (1280x800) and desk
        // (1920x1080) widths, and the context rail's ultrawide width.
        Contrast::Standard => vec![
            Case::new("library", Scenario::Example(Route::Library), (960, 600)),
            Case::new("settings", Scenario::Example(Route::Settings), (960, 600)),
            Case::new("launch-log", Scenario::Example(Route::Logs), (960, 600)),
            Case::new("library-1280x800", Scenario::Rails, (1280, 800)),
            Case::new("library-1920x1080", Scenario::Rails, (1920, 1080)),
            Case::new("library-3440x1440", Scenario::Rails, (3440, 1440)),
            Case::new("library-list-1280x800", Scenario::RailsList, (1280, 800)),
            Case::new("hero-detail-1280x800", Scenario::Hero, (1280, 800)),
            Case::new("hero-detail-1920x1080", Scenario::Hero, (1920, 1080)),
            Case::new("hero-detail-3440x1440", Scenario::Hero, (3440, 1440)),
            Case::new(
                "hero-background-1280x800",
                Scenario::HeroBackground,
                (1280, 800),
            ),
            Case::new(
                "hero-background-2560x1440",
                Scenario::HeroBackground,
                (2560, 1440),
            ),
            Case::new(
                "hero-launch-options-1280x800",
                Scenario::HeroLaunchOptions,
                (1280, 800),
            ),
            Case::new(
                "hero-launch-options-1440x900",
                Scenario::HeroLaunchOptions,
                (1440, 900),
            ),
            Case::new(
                "hero-launch-options-1920x1080",
                Scenario::HeroLaunchOptions,
                (1920, 1080),
            ),
            Case::new(
                "hero-launch-options-2560x1440",
                Scenario::HeroLaunchOptions,
                (2560, 1440),
            ),
            Case::new("profile-editor-1280x800", Scenario::Editor, (1280, 800)),
            Case::new("profile-editor-1920x1080", Scenario::Editor, (1920, 1080)),
        ],
        // The high-contrast Library example and Hero Launch options (M3-08).
        Contrast::High => {
            let mut cases = vec![Case::new(
                "library-high-contrast",
                Scenario::Example(Route::Library),
                (960, 600),
            )];
            for &(width, height) in M3_VIEWPORTS {
                cases.push(Case::new(
                    format!("hero-launch-options-{width}x{height}-high-contrast"),
                    Scenario::HeroLaunchOptions,
                    (width, height),
                ));
            }
            cases
        }
    };
    let suffix = match contrast {
        Contrast::Standard => "",
        Contrast::High => "-high-contrast",
    };
    for &(surface, scenario) in M3_SURFACES {
        for &(width, height) in M3_VIEWPORTS {
            cases.push(Case::new(
                format!("{surface}-{width}x{height}{suffix}"),
                scenario,
                (width, height),
            ));
        }
    }
    cases
}

/// Renders every case of `contrast` offscreen and checks it against its
/// approved image.
fn compare_cases(contrast: Contrast) -> Result<()> {
    use gpui_kit::test::TestWindowExt as _;

    let mut approvals = pixels::Approvals::from_env()?;
    let fixture = fixture_app()?;
    let text_system = gpui_platform::current_platform(true).text_system();
    let mut cx = HeadlessAppContext::with_platform(
        text_system,
        Arc::new(IconAssets::new(gpui_kit_assets::Assets)),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        initialize(cx);
        fonts::register(cx)
    })?;
    if contrast == Contrast::High {
        // The same path as the Accessibility setting: CrossHook's theme, Kit's
        // and gpui's reduced motion together.
        cx.update(|cx| {
            crosshook_ui::app::apply_theme(
                ThemeOptions {
                    contrast,
                    reduced_motion: true,
                    ..ThemeOptions::default()
                },
                cx,
            );
        });
    }

    for case in cases(contrast) {
        let window = open_case(&mut cx, &fixture, &case)?;
        // GPUI's test display defaults to 2×. Set a fixed device pixel scale.
        cx.simulate_window_scale_factor_change(window, 1.0);
        cx.run_until_parked();
        cx.update_window(window, |_, window, cx| window.render_frame(cx))?;
        let actual = cx.capture_screenshot(window)?;
        approvals.check(&case.name, case.viewport, &actual)?;
        cx.update_window(window, |_, window, _| window.remove_window())?;
    }
    approvals.finish()
}

/// Opens the window of one case.
fn open_case(
    cx: &mut HeadlessAppContext,
    fixture: &crosshook_ui::testing::FixtureApp,
    case: &Case,
) -> Result<AnyWindowHandle> {
    let viewport = case.viewport;
    Ok(match case.scenario {
        Scenario::Example(route) => {
            let data = ExampleData::load(fixture)?;
            cx.update(|cx| open_root_at(logical(viewport), cx, support::build(data, route)))?
                .0
        }
        Scenario::Rails => cx.update(|cx| library_rails::open(cx, viewport))?,
        Scenario::RailsList => cx.update(|cx| {
            library_rails::open_in(
                cx,
                viewport,
                crosshook_view_model::library::LibraryViewMode::List,
            )
        })?,
        Scenario::Hero => hero_shell::open(cx, viewport)?,
        Scenario::HeroBackground => hero_shell::open_with_background(cx, viewport)?,
        Scenario::HeroLaunchOptions => hero_shell::open_launch_options(cx, viewport)?,
        Scenario::Editor => {
            // The editor answers its loads at once; one drain settles them.
            let (window, view) =
                cx.update(|cx| open_root_at(logical(viewport), cx, fixture_editor()))?;
            cx.run_until_parked();
            ensure!(
                cx.update(|cx| view.read(cx).editor().load_state()
                    == &crosshook_view_model::profile::editor::LoadState::Ready),
                "{}: the fixture editor did not load",
                case.name
            );
            window
        }
        Scenario::Install(tab) => m3_install::open(cx, viewport, tab)?,
        Scenario::PrefixDeps => m3_prefix_deps::open(cx, viewport)?,
        Scenario::ProtonManager => m3_proton_manager::open(cx, viewport)?,
        Scenario::Settings(section) => m3_settings::open(cx, viewport, section)?,
        Scenario::Onboarding(stage) => m3_onboarding::open(cx, viewport, stage)?,
        Scenario::NagBanners => m3_nags::open(cx, viewport)?,
    })
}
