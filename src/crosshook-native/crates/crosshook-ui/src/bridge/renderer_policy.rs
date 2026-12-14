//! Phase A hook: probes the GPU environment, reads the renderer crash markers
//! (`renderer_breaker`) and the renderer and display/accessibility preferences
//! (the theme options, the shell layout and the saved panes) from
//! `settings.toml` and applies the renderer override before CrossHook starts
//! any thread (`EnvPolicy`, run inside `pre_runtime` after both migrations
//! and the Flatpak gate, so settings resolve to the right directory). The
//! event loop starts from the same read. The host's handheld signals
//! (`HandheldEnv::detect`) and primary display select a fallback glyph set.
//! The explicit controller preference determines the initial theme (YAN-845).

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use crosshook_app::bootstrap::{EnvPolicy, PreRuntimeEnv};
use crosshook_core::platform::inherited_env::{self, InheritedEnvRestore};
use crosshook_core::platform::{GpuEnvironment, HandheldEnv};
use crosshook_core::settings::{
    AppSettingsData, ControllerMode, HighContrastPreference, ReducedMotionPreference,
    SettingsStore, UiRenderer,
};
use crosshook_widgets::theme::ThemeOptions;

use super::controller_session::ControllerStartup;
use super::layout_prefs::{layout_prefs, window_size, WindowSize};
use super::pane_prefs::{pane_prefs, PaneState};
use super::renderer_breaker::Breaker;
use super::theme_prefs::theme_options;
use crate::platform::renderer::{
    self, EnvAccess, FileProbe, GpuFacts, NvidiaExtensionIssue, RendererInputs, RendererPlan,
};
use crate::shell::LayoutPrefs;

/// The display preferences the event loop starts with.
#[derive(Debug, Clone)]
pub(super) struct StartupUi {
    pub theme: ThemeOptions,
    pub high_contrast: HighContrastPreference,
    pub reduced_motion: ReducedMotionPreference,
    pub layout: LayoutPrefs,
    /// `[ui].window_width`/`window_height`; `None` opens the window at its centred default.
    pub window_size: Option<WindowSize>,
    pub palette_recent: Vec<String>,
    /// `[ui.panes]`, handed to the pane writer when the session starts.
    pub panes: BTreeMap<String, PaneState>,
    /// The raw controller preference and the host signals, for the session's final
    /// resolution once the display is known.
    pub controller: ControllerStartup,
}

/// Phase A's [`EnvPolicy`]: applies the renderer plan and hands it out through `slot`, with
/// the display and accessibility preferences (theme options, layout, panes) through `ui`.
pub(super) struct StartupEnvPolicy {
    flag: Option<String>,
    slot: Arc<OnceLock<RendererPlan>>,
    ui: Arc<OnceLock<StartupUi>>,
}

impl StartupEnvPolicy {
    pub(super) fn new(
        flag: Option<String>,
        slot: Arc<OnceLock<RendererPlan>>,
        ui: Arc<OnceLock<StartupUi>>,
    ) -> Self {
        Self { flag, slot, ui }
    }
}

impl EnvPolicy for StartupEnvPolicy {
    fn apply(&self, env: &mut PreRuntimeEnv<'_>) {
        let prefs = read_startup_prefs();
        // The glyph fallback also applies when the settings file is absent or unreadable.
        let handheld = HandheldEnv::detect();
        // Probed before the plan changes any loader variable, so the
        // overrides it reports are the user's own (M5-03).
        let gpu = gpu_facts(&GpuEnvironment::probe());
        let breaker = if super::bench::enabled() {
            Breaker::disabled()
        } else {
            Breaker::open()
        };
        let mut breaker_warnings = Vec::new();
        let crash = breaker.read(&mut breaker_warnings);
        let inputs = RendererInputs {
            flag: self.flag.clone(),
            settings: prefs.renderer,
            gpu_device: prefs.gpu_device,
            gpu,
            crash,
        };
        let mut plan = renderer::apply(&inputs, &mut GuardedEnv(env), &SystemFiles);
        // The marker is written by `start` once bootstrap succeeded.
        plan.warnings.extend(breaker_warnings);
        plan.warnings.extend(prefs.warning);
        // Before anything spawns: children get the user's loader variables
        // back, not this process's renderer selection (YAN-2521).
        if inherited_env::install(inherited_env_restore(&plan)).is_err() {
            plan.warnings
                .push("inherited environment restore was already installed".to_owned());
        }
        let _ = self.slot.set(plan);
        let _ = self.ui.set(StartupUi {
            theme: prefs.theme,
            high_contrast: prefs.high_contrast,
            reduced_motion: prefs.reduced_motion,
            layout: prefs.layout,
            window_size: prefs.window_size,
            palette_recent: prefs.palette_recent,
            panes: prefs.panes,
            controller: ControllerStartup {
                preference: prefs.controller_mode,
                env: handheld,
            },
        });
    }
}

/// The probe as the renderer decision's plain inputs (M5-03).
pub(super) fn gpu_facts(gpu: &GpuEnvironment) -> GpuFacts {
    GpuFacts {
        nvidia_present: gpu.nvidia_host_version.is_some()
            || gpu.pci_vendors.iter().any(|vendor| vendor == "0x10de"),
        non_nvidia_gpu: gpu.has_non_nvidia_gpu(),
        nvidia_extension: gpu.nvidia_issue().map(|issue| NvidiaExtensionIssue {
            description: issue.describe(),
            wanted_extension: issue.wanted_extension(),
        }),
        env_overrides: gpu
            .env_overrides
            .iter()
            .map(|(key, _)| key.clone())
            .collect(),
        report: gpu.report(),
    }
}

/// What children must get back: the user's value (or none) of every loader
/// variable the plan changed on this process.
pub(super) fn inherited_env_restore(plan: &RendererPlan) -> InheritedEnvRestore {
    let mut restore = InheritedEnvRestore::new();
    for (key, original) in &plan.originals {
        restore.record(key, original.clone());
    }
    restore
}

/// The startup preferences `settings.toml` holds, read synchronously in Phase A: the
/// renderer and `[ui]` fields, the display/accessibility options (the theme options come from
/// the top-level `high_contrast`, `reduced_motion`, density and scale settings), the shell
/// layout and the saved panes.
#[derive(Debug)]
pub(super) struct StartupPrefs {
    /// `None` when unset (`auto`) or unreadable.
    renderer: Option<String>,
    gpu_device: Option<String>,
    /// Defaults when the file is missing or unreadable. Its `controller_mode` is only the
    /// explicit `on`; the session replaces it with the resolved value (`controller_session`).
    theme: ThemeOptions,
    /// The raw `[ui].controller_mode`, unresolved. `auto` (the default) when the file is
    /// missing or unreadable, so those still get detected instead of silently staying off.
    controller_mode: ControllerMode,
    high_contrast: HighContrastPreference,
    reduced_motion: ReducedMotionPreference,
    pub(super) layout: LayoutPrefs,
    pub(super) window_size: Option<WindowSize>,
    pub(super) palette_recent: Vec<String>,
    pub(super) panes: BTreeMap<String, PaneState>,
    /// Set when the file exists but could not be read.
    warning: Option<String>,
}

impl Default for StartupPrefs {
    fn default() -> Self {
        // No host I/O here: the detectors run once in `apply`, whatever this holds.
        Self {
            renderer: None,
            gpu_device: None,
            theme: ThemeOptions::default(),
            controller_mode: ControllerMode::default(),
            high_contrast: HighContrastPreference::default(),
            reduced_motion: ReducedMotionPreference::default(),
            layout: layout_prefs(&AppSettingsData::default()),
            window_size: None,
            palette_recent: Vec::new(),
            panes: BTreeMap::new(),
            warning: None,
        }
    }
}

/// The default layout, for a Phase A that did not run the policy.
pub(super) fn read_startup_prefs_defaults() -> LayoutPrefs {
    StartupPrefs::default().layout
}

fn read_startup_prefs() -> StartupPrefs {
    match SettingsStore::try_new() {
        Ok(store) => read_startup_prefs_from(&store),
        Err(_) => unreadable("settings directory could not be resolved"),
    }
}

/// The preferences in `store`; defaults when its file is missing.
pub(super) fn read_startup_prefs_from(store: &SettingsStore) -> StartupPrefs {
    // Never create the config directory from Phase A: a missing file means
    // no preference, and Phase B's stores create it as usual.
    #[allow(clippy::disallowed_methods)] // Phase A: single-threaded, before gpui exists
    if !store.settings_path().is_file() {
        return StartupPrefs::default();
    }
    match store.load() {
        Ok(settings) => StartupPrefs {
            renderer: (settings.ui.renderer != UiRenderer::Auto)
                .then(|| settings.ui.renderer.as_str().to_owned()),
            theme: theme_options(&settings),
            controller_mode: settings.ui.controller_mode,
            high_contrast: settings.high_contrast,
            reduced_motion: settings.reduced_motion,
            layout: layout_prefs(&settings),
            window_size: window_size(&settings),
            panes: pane_prefs(&settings),
            gpu_device: settings.ui.gpu_device,
            palette_recent: settings
                .ui
                .palette_recent
                .into_iter()
                .filter(|id| crate::shell::commands::known(id))
                .collect(),
            warning: None,
        },
        Err(_) => unreadable("settings.toml could not be read"),
    }
}

/// Preferences for an unreadable `settings.toml`: every preference falls back to its default,
/// and `warning` says why. The wording covers the display/accessibility options too
/// (`high_contrast`, `reduced_motion`), which are top-level settings, not `[ui]`.
fn unreadable(reason: &str) -> StartupPrefs {
    StartupPrefs {
        warning: Some(format!(
            "{reason}; display and accessibility preferences ignored"
        )),
        ..StartupPrefs::default()
    }
}

/// Adapts Phase A's guarded environment handle to the plan's [`EnvAccess`].
struct GuardedEnv<'a, 'b>(&'a mut PreRuntimeEnv<'b>);

impl EnvAccess for GuardedEnv<'_, '_> {
    fn get(&self, key: &str) -> Option<OsString> {
        self.0.var_os(key)
    }
    fn set(&mut self, key: &str, value: &str) {
        self.0.set(key, value);
    }
    fn remove(&mut self, key: &str) {
        self.0.remove(key);
    }
}

/// Real filesystem lookups for the loader manifests.
pub(super) struct SystemFiles;

impl FileProbe for SystemFiles {
    // Phase A, and the window-failure path when no window exists to stall.
    #[allow(clippy::disallowed_methods)]
    fn is_file(&self, path: &Path) -> bool {
        path.is_file()
    }
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)] // test setup on a temporary directory, off the UI thread
mod tests {
    use crosshook_widgets::theme::Contrast;

    use crate::bridge::controller_session;

    use super::*;

    /// A store whose `settings.toml` lives under a temporary directory.
    fn temp_store() -> (tempfile::TempDir, SettingsStore) {
        let dir = tempfile::tempdir().expect("temp dir");
        let store = SettingsStore::with_base_path(dir.path().to_path_buf());
        (dir, store)
    }

    #[test]
    fn unreadable_settings_warn_and_fall_back_to_defaults() {
        let (_dir, store) = temp_store();
        std::fs::create_dir_all(store.settings_path().parent().unwrap()).expect("config dir");
        std::fs::write(store.settings_path(), "not = [valid toml").expect("write settings");

        let prefs = read_startup_prefs_from(&store);
        assert_eq!(
            prefs.warning.as_deref(),
            Some("settings.toml could not be read; display and accessibility preferences ignored")
        );
        assert!(prefs.renderer.is_none() && prefs.gpu_device.is_none());
        assert_eq!(prefs.theme, ThemeOptions::default());
        assert_eq!(prefs.high_contrast, HighContrastPreference::default());
        assert_eq!(prefs.layout, read_startup_prefs_defaults());
    }

    #[test]
    fn missing_settings_are_defaults_without_a_warning_or_a_config_dir() {
        let (_dir, store) = temp_store();
        let prefs = read_startup_prefs_from(&store);
        assert!(prefs.warning.is_none());
        assert!(prefs.renderer.is_none() && prefs.gpu_device.is_none());
        assert_eq!(prefs.theme, ThemeOptions::default());
        assert_eq!(prefs.layout, read_startup_prefs_defaults());
        // Phase A never creates the config directory (Phase B's stores do).
        assert!(!store.settings_path().exists());
    }

    #[test]
    fn settings_flow_into_the_renderer_and_the_display_options() {
        let (_dir, store) = temp_store();
        std::fs::create_dir_all(store.settings_path().parent().unwrap()).expect("config dir");
        std::fs::write(
            store.settings_path(),
            "high_contrast = true\n\n[ui]\nrenderer = \"gl\"\n",
        )
        .expect("write settings");

        let prefs = read_startup_prefs_from(&store);
        assert!(prefs.warning.is_none());
        assert_eq!(prefs.renderer.as_deref(), Some("gl"));
        assert_eq!(prefs.theme.contrast, Contrast::High);
        assert_eq!(prefs.high_contrast, HighContrastPreference::On);
    }

    #[test]
    fn the_probe_maps_to_the_decision_inputs() {
        use crosshook_core::platform::GpuEnvironmentIssue;
        let gpu = GpuEnvironment {
            flatpak: true,
            pci_vendors: vec!["0x10de".to_owned()],
            env_overrides: vec![("DRI_PRIME".to_owned(), "1".to_owned())],
            issues: vec![GpuEnvironmentIssue::NvidiaGlExtensionMissing {
                host_version: "615.78.08".to_owned(),
            }],
            ..GpuEnvironment::default()
        };
        let facts = gpu_facts(&gpu);
        assert!(!facts.non_nvidia_gpu);
        assert_eq!(facts.env_overrides, ["DRI_PRIME"]);
        let issue = facts.nvidia_extension.expect("issue");
        assert_eq!(
            issue.wanted_extension,
            "org.freedesktop.Platform.GL.nvidia-615-78-08"
        );
        assert!(issue.description.contains("615.78.08"));
        assert_eq!(facts.report, gpu.report());
    }

    // No test here calls the host detectors: `controller_session::resolve` takes their
    // answer as input, and `HandheldEnv::detect` has the one production call (in `apply`).

    /// The controller mode `prefs` resolves to on a Deck (`deck`) or a desktop.
    fn resolved(prefs: &StartupPrefs, deck: bool) -> controller_session::ControllerSession {
        let env = HandheldEnv {
            steam_deck: deck,
            ..HandheldEnv::default()
        };
        let startup = ControllerStartup {
            preference: prefs.controller_mode,
            env,
        };
        controller_session::resolve(startup, None)
    }

    #[test]
    fn default_prefs_hold_auto_and_do_no_host_io() {
        let prefs = StartupPrefs::default();
        assert_eq!(prefs.controller_mode, ControllerMode::Auto);
        assert!(!prefs.theme.controller_mode);
    }

    #[test]
    fn missing_settings_keep_deck_glyphs_and_wait_for_input() {
        let (_dir, store) = temp_store();
        let prefs = read_startup_prefs_from(&store);
        assert_eq!(prefs.controller_mode, ControllerMode::Auto);
        let controller = resolved(&prefs, true);
        assert!(controller.steam_deck);
        assert!(!controller.enabled);
    }

    #[test]
    fn loaded_settings_keep_the_raw_mode() {
        let (_dir, store) = temp_store();
        let mut settings = AppSettingsData::default();
        settings.ui.controller_mode = ControllerMode::Off;
        store.save(&settings).expect("settings save");
        let off = read_startup_prefs_from(&store);
        assert_eq!(off.controller_mode, ControllerMode::Off);
        // An explicit `off` wins on a Deck.
        assert!(!resolved(&off, true).enabled);

        settings.ui.controller_mode = ControllerMode::On;
        store.save(&settings).expect("settings save");
        let on = read_startup_prefs_from(&store);
        assert_eq!(on.controller_mode, ControllerMode::On);
        // An explicit `on` wins off it.
        assert!(resolved(&on, false).enabled);
    }

    #[test]
    #[allow(clippy::disallowed_methods)] // writes a fixture; never runs on a UI thread
    fn unreadable_settings_keep_deck_glyphs_and_wait_for_input() {
        let (_dir, store) = temp_store();
        std::fs::write(store.settings_path(), b"[ui controller_mode = ").expect("settings");
        let prefs = read_startup_prefs_from(&store);
        assert!(prefs.warning.is_some());
        assert_eq!(prefs.controller_mode, ControllerMode::Auto);
        let controller = resolved(&prefs, true);
        assert!(controller.steam_deck);
        assert!(!controller.enabled);
    }
}
