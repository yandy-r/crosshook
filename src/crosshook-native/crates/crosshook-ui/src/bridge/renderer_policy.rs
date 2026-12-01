//! Phase A hook: applies the renderer override before CrossHook starts any
//! thread (`EnvPolicy`, run inside `pre_runtime` after both migrations and
//! the Flatpak gate, so settings resolve to the right directory). The same
//! `settings.toml` read also yields the theme options for the event loop.

use std::ffi::OsString;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use crosshook_app::bootstrap::{EnvPolicy, PreRuntimeEnv};
use crosshook_core::settings::{SettingsStore, UiRenderer};
use crosshook_widgets::theme::ThemeOptions;

use super::theme_prefs::theme_options;
use crate::platform::renderer::{self, EnvAccess, FileProbe, RendererInputs, RendererPlan};

/// Applies the renderer plan in Phase A and hands it out through `slot`, with
/// the theme options through `theme`.
pub(super) struct RendererEnvPolicy {
    flag: Option<String>,
    slot: Arc<OnceLock<RendererPlan>>,
    theme: Arc<OnceLock<ThemeOptions>>,
}

impl RendererEnvPolicy {
    pub(super) fn new(
        flag: Option<String>,
        slot: Arc<OnceLock<RendererPlan>>,
        theme: Arc<OnceLock<ThemeOptions>>,
    ) -> Self {
        Self { flag, slot, theme }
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
        let _ = self.slot.set(plan);
        let _ = self.theme.set(prefs.theme);
    }
}

/// `[ui]` renderer preferences, read synchronously in Phase A.
#[derive(Debug, Default)]
struct UiPrefs {
    /// `None` when unset (`auto`) or unreadable.
    renderer: Option<String>,
    gpu_device: Option<String>,
    /// Defaults when the file is missing or unreadable.
    theme: ThemeOptions,
    warning: Option<String>,
}

fn read_ui_prefs() -> UiPrefs {
    let store = match SettingsStore::try_new() {
        Ok(store) => store,
        Err(_) => return unreadable("settings directory could not be resolved"),
    };
    // Never create the config directory from Phase A: a missing file means
    // no preference, and Phase B's stores create it as usual.
    if !store.settings_path().is_file() {
        return UiPrefs::default();
    }
    match store.load() {
        Ok(settings) => UiPrefs {
            renderer: (settings.ui.renderer != UiRenderer::Auto)
                .then(|| settings.ui.renderer.as_str().to_owned()),
            theme: theme_options(&settings),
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
    fn is_file(&self, path: &Path) -> bool {
        path.is_file()
    }
}
