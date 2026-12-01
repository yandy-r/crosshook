//! Phase A hook: applies the renderer override before CrossHook starts any
//! thread (`EnvPolicy`, run inside `pre_runtime` after both migrations and
//! the Flatpak gate, so settings resolve to the right directory). The same
//! `settings.toml` read also yields the theme options, the shell layout and
//! the saved panes for the event loop.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use crosshook_app::bootstrap::{EnvPolicy, PreRuntimeEnv};
use crosshook_core::platform::inherited_env::{self, InheritedEnvRestore};
use crosshook_core::settings::{
    AppSettingsData, HighContrastPreference, ReducedMotionPreference, SettingsStore, UiRenderer,
};
use crosshook_widgets::theme::ThemeOptions;

use super::layout_prefs::layout_prefs;
use super::pane_prefs::{pane_prefs, PaneState};
use super::theme_prefs::theme_options;
use crate::platform::renderer::{self, EnvAccess, FileProbe, RendererInputs, RendererPlan};
use crate::shell::LayoutPrefs;

/// The display preferences the event loop starts with.
#[derive(Debug, Clone)]
pub(super) struct StartupUi {
    pub theme: ThemeOptions,
    pub high_contrast: HighContrastPreference,
    pub reduced_motion: ReducedMotionPreference,
    pub layout: LayoutPrefs,
    /// `[ui.panes]`, handed to the pane writer when the session starts.
    pub panes: BTreeMap<String, PaneState>,
}

/// Applies the renderer plan in Phase A and hands it out through `slot`, with
/// the theme options and layout through `ui`.
pub(super) struct RendererEnvPolicy {
    flag: Option<String>,
    slot: Arc<OnceLock<RendererPlan>>,
    ui: Arc<OnceLock<StartupUi>>,
}

impl RendererEnvPolicy {
    pub(super) fn new(
        flag: Option<String>,
        slot: Arc<OnceLock<RendererPlan>>,
        ui: Arc<OnceLock<StartupUi>>,
    ) -> Self {
        Self { flag, slot, ui }
    }
}

impl EnvPolicy for RendererEnvPolicy {
    fn apply(&self, env: &mut PreRuntimeEnv<'_>) {
        let prefs = read_ui_prefs();
        let inputs = RendererInputs {
            flag: self.flag.clone(),
            settings: prefs.renderer,
            gpu_device: prefs.gpu_device,
        };
        let mut plan = renderer::apply(&inputs, &mut GuardedEnv(env), &SystemFiles);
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
            panes: prefs.panes,
        });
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

/// `[ui]` preferences, read synchronously in Phase A.
#[derive(Debug)]
pub(super) struct UiPrefs {
    /// `None` when unset (`auto`) or unreadable.
    renderer: Option<String>,
    gpu_device: Option<String>,
    /// Defaults when the file is missing or unreadable.
    theme: ThemeOptions,
    high_contrast: HighContrastPreference,
    reduced_motion: ReducedMotionPreference,
    pub(super) layout: LayoutPrefs,
    pub(super) panes: BTreeMap<String, PaneState>,
    warning: Option<String>,
}

impl Default for UiPrefs {
    fn default() -> Self {
        Self {
            renderer: None,
            gpu_device: None,
            theme: ThemeOptions::default(),
            high_contrast: HighContrastPreference::default(),
            reduced_motion: ReducedMotionPreference::default(),
            layout: layout_prefs(&AppSettingsData::default()),
            panes: BTreeMap::new(),
            warning: None,
        }
    }
}

/// The default layout, for a Phase A that did not run the policy.
pub(super) fn read_ui_prefs_defaults() -> LayoutPrefs {
    UiPrefs::default().layout
}

fn read_ui_prefs() -> UiPrefs {
    match SettingsStore::try_new() {
        Ok(store) => read_ui_prefs_from(&store),
        Err(_) => unreadable("settings directory could not be resolved"),
    }
}

/// The `[ui]` preferences in `store`; defaults when its file is missing.
pub(super) fn read_ui_prefs_from(store: &SettingsStore) -> UiPrefs {
    // Never create the config directory from Phase A: a missing file means
    // no preference, and Phase B's stores create it as usual.
    #[allow(clippy::disallowed_methods)] // Phase A: single-threaded, before gpui exists
    if !store.settings_path().is_file() {
        return UiPrefs::default();
    }
    match store.load() {
        Ok(settings) => UiPrefs {
            renderer: (settings.ui.renderer != UiRenderer::Auto)
                .then(|| settings.ui.renderer.as_str().to_owned()),
            theme: theme_options(&settings),
            high_contrast: settings.high_contrast,
            reduced_motion: settings.reduced_motion,
            layout: layout_prefs(&settings),
            panes: pane_prefs(&settings),
            gpu_device: settings.ui.gpu_device,
            warning: None,
        },
        Err(_) => unreadable("settings.toml could not be read"),
    }
}

fn unreadable(reason: &str) -> UiPrefs {
    UiPrefs {
        warning: Some(format!("{reason}; [ui] preferences ignored")),
        ..UiPrefs::default()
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
