//! Native ↔ Classic `settings.toml` round trip (YAN-905): the native writers
//! (the Settings page patch, the layout, pane and library view preferences)
//! and Classic's form save (`settings_load` → `toSettingsSaveRequest` →
//! `settings_save`) take turns on one file. No key is lost, `[ui]` and
//! unknown keys survive both ways, and each side's edit is the only change.

use std::path::Path;

use crosshook_app::services::settings::{SettingsSaveRequest, SettingsService};
use crosshook_core::settings::{
    ControllerMode, LibraryViewMode, PanePrefs, SettingsStore, UiDensity, UiRenderer,
};
use crosshook_view_model::settings::{
    ControllerChoice, DensityChoice, RendererChoice, SettingsPatch,
};

use super::apply_patch;
use crate::bridge::toml_parity::{assert_kept, leaves};

/// A file an older or newer build wrote: unknown keys at the top level, in
/// `[ui]`, in a pane entry, in `[config_history]` and a whole unknown table.
const SEED: &str = r#"offline_mode = true
log_filter = "debug"
future_top_level = "kept"

[ui]
ui_scale = 1.0
future_ui_key = "kept"

[ui.panes.library-split]
size = 300
collapsed = false
future_pane_key = 7

[config_history]
max_revisions = 25
future_history_key = true

[future_table]
nested = { value = 1 }
"#;

/// The keys Classic's `toSettingsSaveRequest` copies from the loaded
/// settings (`src/types/settings.ts`); the two dismissal stamps are added
/// only when set, as there.
const CLASSIC_REQUEST_KEYS: &[&str] = &[
    "auto_load_last_profile",
    "last_used_profile",
    "community_taps",
    "onboarding_completed",
    "offline_mode",
    "high_contrast",
    "reduced_motion",
    "default_proton_path",
    "default_launch_method",
    "default_bundled_optimization_preset_id",
    "default_trainer_loading_mode",
    "log_filter",
    "console_drawer_collapsed_default",
    "recent_files_limit",
    "profiles_directory",
    "protontricks_binary_path",
    "auto_install_prefix_deps",
    "discovery_enabled",
    "external_trainer_sources",
    "protonup_auto_suggest",
    "protonup_binary_path",
    "protonup_default_provider",
    "protonup_default_install_root",
    "protonup_include_prereleases",
    "umu_preference",
    "umu_database_lookup",
    "host_tool_dashboard_dismissed_hints",
    "host_tool_dashboard_default_category_filter",
    "config_history",
];

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("test runtime")
}

fn service(dir: &Path) -> SettingsService {
    SettingsService::new(
        SettingsStore::with_base_path(dir.to_path_buf()),
        dir.join("profiles"),
    )
}

fn file(dir: &Path) -> String {
    std::fs::read_to_string(dir.join("settings.toml")).expect("settings.toml")
}

/// The native writers, each through `SettingsService::update` as the bridge
/// runs them: the Settings page patch (`settings::writer`), the layout
/// (`layout_prefs`), a pane (`pane_prefs`) and the library view mode.
async fn native_save(settings: &SettingsService) {
    let patch = SettingsPatch {
        renderer: Some(RendererChoice::Gl),
        ui_scale: Some(1.25),
        density: Some(DensityChoice::Compact),
        controller: Some(ControllerChoice::On),
        default_proton_path: Some("/compat/GE-Proton".to_owned()),
        ..SettingsPatch::default()
    };
    settings
        .update(move |data| apply_patch(data, &patch))
        .await
        .expect("page patch");
    settings
        .update(|data| {
            data.ui.sidebar_collapsed = true;
            data.ui.inspector_width = 360;
            data.ui.console_drawer_height = 300;
        })
        .await
        .expect("layout");
    settings
        .update(|data| {
            data.ui
                .panes
                .insert("hero-split".to_owned(), PanePrefs::new(420, true));
        })
        .await
        .expect("pane");
    settings
        .update(|data| data.ui.library_view_mode = Some(LibraryViewMode::List))
        .await
        .expect("library view");
}

/// Classic's form save: the IPC load, the request built from it the way
/// `toSettingsSaveRequest` does, one edit, and `settings_save`.
async fn classic_save(settings: &SettingsService, edit: impl FnOnce(&mut SettingsSaveRequest)) {
    let loaded = crosshook_app::ipc::settings::load(settings)
        .await
        .expect("settings_load");
    let loaded = serde_json::to_value(loaded).expect("IPC JSON");
    let mut request = serde_json::Map::new();
    for key in CLASSIC_REQUEST_KEYS {
        let value = loaded.get(*key).unwrap_or_else(|| panic!("IPC has {key}"));
        request.insert((*key).to_owned(), value.clone());
    }
    for stamp in [
        "install_nag_dismissed_at",
        "steam_deck_caveats_dismissed_at",
    ] {
        if let Some(value) = loaded.get(stamp).filter(|value| !value.is_null()) {
            request.insert(stamp.to_owned(), value.clone());
        }
    }
    let mut request: SettingsSaveRequest =
        serde_json::from_value(request.into()).expect("Classic request shape");
    edit(&mut request);
    settings.save_request(request).await.expect("settings_save");
}

#[test]
fn native_then_classic_then_native_keeps_every_key() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("settings.toml"), SEED).expect("seed");
    let settings = service(dir.path());
    let runtime = runtime();

    runtime.block_on(native_save(&settings));
    let native = leaves(&file(dir.path()));
    assert_kept(
        &leaves(SEED),
        &native,
        &[("ui.ui_scale", toml::Value::Float(1.25))],
        "native save over the seed",
    );
    assert_eq!(
        native.get("ui.renderer"),
        Some(&toml::Value::String("gl".to_owned()))
    );

    runtime.block_on(classic_save(&settings, |request| {
        request.offline_mode = false;
    }));
    let classic = leaves(&file(dir.path()));
    assert_kept(
        &native,
        &classic,
        &[("offline_mode", toml::Value::Boolean(false))],
        "Classic save over the native file",
    );

    // The native side reads back what both wrote and saves again.
    let data = runtime.block_on(settings.load()).expect("native read").data;
    assert_eq!(data.ui.renderer, UiRenderer::Gl);
    assert!((data.ui.ui_scale - 1.25).abs() < f64::EPSILON);
    assert_eq!(data.ui.density, UiDensity::Compact);
    assert_eq!(data.ui.controller_mode, ControllerMode::On);
    assert_eq!(data.ui.library_view_mode, Some(LibraryViewMode::List));
    assert!(data.ui.sidebar_collapsed);
    assert_eq!(
        data.ui.panes.get("hero-split"),
        Some(&PanePrefs::new(420, true))
    );
    assert_eq!(data.default_proton_path, "/compat/GE-Proton");
    assert!(!data.offline_mode, "Classic's edit is read natively");

    let patch = SettingsPatch {
        renderer: Some(RendererChoice::Vulkan),
        ..SettingsPatch::default()
    };
    runtime
        .block_on(settings.update(move |data| apply_patch(data, &patch)))
        .expect("second native save");
    assert_kept(
        &classic,
        &leaves(&file(dir.path())),
        &[("ui.renderer", toml::Value::String("vulkan".to_owned()))],
        "native save over the Classic file",
    );
}

#[test]
fn classic_first_keeps_the_native_ui_table_it_never_shows() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("settings.toml"), SEED).expect("seed");
    let settings = service(dir.path());
    let runtime = runtime();

    runtime.block_on(native_save(&settings));
    let native = leaves(&file(dir.path()));
    // Two Classic saves in a row (a second form edit) still keep `[ui]`.
    runtime.block_on(classic_save(&settings, |request| {
        request.log_filter = "warn".to_owned();
    }));
    runtime.block_on(classic_save(&settings, |request| {
        request.recent_files_limit = 15;
    }));
    assert_kept(
        &native,
        &leaves(&file(dir.path())),
        &[
            ("log_filter", toml::Value::String("warn".to_owned())),
            ("recent_files_limit", toml::Value::Integer(15)),
        ],
        "two Classic saves over the native file",
    );
}
