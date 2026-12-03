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
mod support;

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
};

use anyhow::{bail, ensure, Context as _, Result};
use crosshook_ui::testing::{fixture_app, fixture_editor, initialize, open_root_at};
use crosshook_widgets::{
    icons::IconAssets,
    theme::{fonts, Contrast, Theme, ThemeOptions},
};
use gpui::HeadlessAppContext;
use image::{Rgba, RgbaImage};
use sha2::{Digest as _, Sha256};
use support::{ExampleData, Route};

const WORKER: &str = "CROSSHOOK_SNAPSHOT_WORKER";
const CONTRAST_WORKER: &str = "CROSSHOOK_CONTRAST_SNAPSHOT_WORKER";

#[test]
fn approved_pixels() -> Result<()> {
    if env::var_os(WORKER).is_some() {
        return compare_cases();
    }
    let icd = lavapipe_manifest()?;
    let runtime = tempfile::tempdir()?;
    let status = Command::new(env::current_exe()?)
        .args(["--exact", "approved_pixels", "--nocapture"])
        .env(WORKER, "1")
        .env("VK_DRIVER_FILES", icd)
        .env_remove("VK_ICD_FILENAMES")
        .env_remove("VK_ADD_DRIVER_FILES")
        // The gpui wgpu instance exposes Vulkan and GL. Disable EGL so Vulkan
        // is the sole available backend and lavapipe is its only driver.
        .env("__EGL_VENDOR_LIBRARY_FILENAMES", "/dev/null")
        .env("XDG_RUNTIME_DIR", runtime.path())
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("WAYLAND_SOCKET")
        .env_remove("XDG_ACTIVATION_TOKEN")
        .env_remove("ZED_DEVICE_ID")
        .env_remove("SEED")
        .status()?;
    ensure!(
        status.success(),
        "offscreen snapshot worker exited with {status}"
    );
    Ok(())
}

#[test]
fn approved_high_contrast_pixels() -> Result<()> {
    if env::var_os(CONTRAST_WORKER).is_some() {
        return compare_high_contrast_case();
    }
    let icd = lavapipe_manifest()?;
    let runtime = tempfile::tempdir()?;
    let status = Command::new(env::current_exe()?)
        .args(["--exact", "approved_high_contrast_pixels", "--nocapture"])
        .env(CONTRAST_WORKER, "1")
        .env("VK_DRIVER_FILES", icd)
        .env_remove("VK_ICD_FILENAMES")
        .env_remove("VK_ADD_DRIVER_FILES")
        .env("__EGL_VENDOR_LIBRARY_FILENAMES", "/dev/null")
        .env("XDG_RUNTIME_DIR", runtime.path())
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("WAYLAND_SOCKET")
        .env_remove("XDG_ACTIVATION_TOKEN")
        .env_remove("ZED_DEVICE_ID")
        .env_remove("SEED")
        .status()?;
    ensure!(
        status.success(),
        "high-contrast offscreen snapshot worker exited with {status}"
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
enum Scenario {
    /// The example pages of `tests/support`.
    Example(Route),
    /// The real shell on the Library, over the rails fixture.
    Rails,
    /// The same in the list view.
    RailsList,
    /// The real shell on Hero Detail over deterministic data.
    Hero,
    /// The real shell on Hero Detail's Launch options tab.
    HeroLaunchOptions,
    /// The profile editor over its fixture profile.
    Editor,
}

fn compare_cases() -> Result<()> {
    use gpui_kit::test::TestWindowExt as _;

    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let approved = crate_dir.join("tests/snapshots");
    let artifacts = env::var_os("CROSSHOOK_SNAPSHOT_ARTIFACTS")
        .map(PathBuf::from)
        .unwrap_or_else(|| crate_dir.join("../../target/ui-snapshots"));
    let reference = env::var_os("CROSSHOOK_SNAPSHOT_REFERENCE_DIR").map(PathBuf::from);
    let bless = env::var("CROSSHOOK_UPDATE_SNAPSHOTS").as_deref() == Ok("1");
    fs::create_dir_all(&artifacts)?;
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

    let mut changed = Vec::new();
    // Every core-loop screen at the Steam Deck (1280x800) and desk (1920x1080)
    // widths, and the context rail's ultrawide width.
    for (name, scenario, viewport) in [
        ("library", Scenario::Example(Route::Library), (960, 600)),
        ("settings", Scenario::Example(Route::Settings), (960, 600)),
        ("launch-log", Scenario::Example(Route::Logs), (960, 600)),
        ("library-1280x800", Scenario::Rails, (1280, 800)),
        ("library-1920x1080", Scenario::Rails, (1920, 1080)),
        ("library-3440x1440", Scenario::Rails, (3440, 1440)),
        ("library-list-1280x800", Scenario::RailsList, (1280, 800)),
        ("hero-detail-1280x800", Scenario::Hero, (1280, 800)),
        ("hero-detail-1920x1080", Scenario::Hero, (1920, 1080)),
        ("hero-detail-3440x1440", Scenario::Hero, (3440, 1440)),
        (
            "hero-launch-options-1280x800",
            Scenario::HeroLaunchOptions,
            (1280, 800),
        ),
        (
            "hero-launch-options-1440x900",
            Scenario::HeroLaunchOptions,
            (1440, 900),
        ),
        (
            "hero-launch-options-1920x1080",
            Scenario::HeroLaunchOptions,
            (1920, 1080),
        ),
        (
            "hero-launch-options-2560x1440",
            Scenario::HeroLaunchOptions,
            (2560, 1440),
        ),
        ("profile-editor-1280x800", Scenario::Editor, (1280, 800)),
        ("profile-editor-1920x1080", Scenario::Editor, (1920, 1080)),
    ] {
        let window = match scenario {
            Scenario::Example(route) => {
                let data = ExampleData::load(&fixture)?;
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
            Scenario::Hero => hero_shell::open(&mut cx, viewport)?,
            Scenario::HeroLaunchOptions => hero_shell::open_launch_options(&mut cx, viewport)?,
            Scenario::Editor => {
                // The editor answers its loads at once; one drain settles them.
                let (window, view) =
                    cx.update(|cx| open_root_at(logical(viewport), cx, fixture_editor()))?;
                cx.run_until_parked();
                ensure!(
                    cx.update(|cx| view.read(cx).editor().load_state()
                        == &crosshook_view_model::profile::editor::LoadState::Ready),
                    "{name}: the fixture editor did not load"
                );
                window
            }
        };
        // GPUI's test display defaults to 2×. Set a fixed device pixel scale.
        cx.simulate_window_scale_factor_change(window, 1.0);
        cx.run_until_parked();
        cx.update_window(window, |_, window, cx| window.render_frame(cx))?;
        let actual = cx.capture_screenshot(window)?;
        ensure!(
            actual.dimensions() == viewport,
            "{name}: unexpected viewport {:?}",
            actual.dimensions()
        );
        ensure!(
            actual.pixels().any(|pixel| pixel != actual.get_pixel(0, 0)),
            "{name}: offscreen renderer returned a flat image"
        );
        actual.save(artifacts.join(format!("{name}.actual.png")))?;

        let image_path = approved.join(format!("{name}.png"));
        let hash_path = approved.join(format!("{name}.sha256"));
        let actual_hash = hash(&actual);
        if image_path.exists() {
            let previous = image::open(&image_path)?.into_rgba8();
            if previous != actual {
                save_diff(name, &previous, &actual, &artifacts, "approved")?;
            }
        }
        if let Some(reference) = &reference {
            let path = reference.join(format!("{name}.png"));
            if path.is_file() {
                let previous = image::open(path)?.into_rgba8();
                if previous != actual {
                    save_diff(name, &previous, &actual, &artifacts, "base")?;
                }
            }
        }
        if bless {
            actual.save(&image_path)?;
            fs::write(&hash_path, format!("{actual_hash}\n"))?;
        } else {
            let expected_hash = fs::read_to_string(&hash_path)
                .with_context(|| format!("missing approved hash for {name}"))?;
            let expected_image = image::open(&image_path)?.into_rgba8();
            ensure!(
                expected_hash.trim_end() == hash(&expected_image),
                "{name}: approved PNG and hash do not match"
            );
            if expected_hash.trim_end() != actual_hash {
                changed.push(name);
            }
        }
        println!("{name} {actual_hash}");
        cx.update_window(window, |_, window, _| window.remove_window())?;
    }
    ensure!(
        changed.is_empty(),
        "changed snapshots: {}. Inspect {} before setting CROSSHOOK_UPDATE_SNAPSHOTS=1.",
        changed.join(", "),
        artifacts.display()
    );
    Ok(())
}

fn compare_high_contrast_case() -> Result<()> {
    use gpui_kit::test::TestWindowExt as _;

    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let approved = crate_dir.join("tests/snapshots");
    let artifacts = env::var_os("CROSSHOOK_SNAPSHOT_ARTIFACTS")
        .map(PathBuf::from)
        .unwrap_or_else(|| crate_dir.join("../../target/ui-snapshots"));
    let bless = env::var("CROSSHOOK_UPDATE_SNAPSHOTS").as_deref() == Ok("1");
    fs::create_dir_all(&artifacts)?;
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
    cx.update(|cx| {
        Theme::set_global(
            Theme::new(ThemeOptions {
                contrast: Contrast::High,
                reduced_motion: true,
                ..ThemeOptions::default()
            }),
            cx,
        );
    });

    let data = ExampleData::load(&fixture)?;
    let (window, _) =
        cx.update(|cx| open_root_at((960., 600.), cx, support::build(data, Route::Library)))?;
    cx.simulate_window_scale_factor_change(window, 1.0);
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| window.render_frame(cx))?;
    let actual = cx.capture_screenshot(window)?;
    ensure!(
        actual.dimensions() == (960, 600),
        "library-high-contrast: unexpected viewport {:?}",
        actual.dimensions()
    );
    ensure!(
        actual.pixels().any(|pixel| pixel != actual.get_pixel(0, 0)),
        "library-high-contrast: offscreen renderer returned a flat image"
    );
    actual.save(artifacts.join("library-high-contrast.actual.png"))?;

    let image_path = approved.join("library-high-contrast.png");
    let hash_path = approved.join("library-high-contrast.sha256");
    let actual_hash = hash(&actual);
    if image_path.exists() {
        let previous = image::open(&image_path)?.into_rgba8();
        if previous != actual {
            save_diff(
                "library-high-contrast",
                &previous,
                &actual,
                &artifacts,
                "approved",
            )?;
        }
    }
    if bless {
        actual.save(&image_path)?;
        fs::write(&hash_path, format!("{actual_hash}\n"))?;
    } else {
        let expected_hash = fs::read_to_string(&hash_path)
            .context("missing approved hash for library-high-contrast")?;
        let expected_image = image::open(&image_path)?.into_rgba8();
        ensure!(
            expected_hash.trim_end() == hash(&expected_image),
            "library-high-contrast: approved PNG and hash do not match"
        );
        ensure!(
            expected_hash.trim_end() == actual_hash,
            "library-high-contrast changed; inspect {} before blessing",
            artifacts.display()
        );
    }
    println!("library-high-contrast {actual_hash}");
    Ok(())
}

fn hash(image: &RgbaImage) -> String {
    let mut hasher = Sha256::new();
    hasher.update(image.width().to_le_bytes());
    hasher.update(image.height().to_le_bytes());
    hasher.update(image.as_raw());
    format!("{:x}", hasher.finalize())
}

fn save_diff(
    name: &str,
    before: &RgbaImage,
    after: &RgbaImage,
    dir: &Path,
    label: &str,
) -> Result<()> {
    before.save(dir.join(format!("{name}.{label}.png")))?;
    let diff = RgbaImage::from_fn(
        before.width().max(after.width()),
        before.height().max(after.height()),
        |x, y| match (
            before.get_pixel_checked(x, y),
            after.get_pixel_checked(x, y),
        ) {
            (Some(a), Some(b)) if a == b => Rgba([a[0] / 4, a[1] / 4, a[2] / 4, 255]),
            _ => Rgba([255, 64, 192, 255]),
        },
    );
    diff.save(dir.join(format!("{name}.{label}-diff.png")))?;
    Ok(())
}
