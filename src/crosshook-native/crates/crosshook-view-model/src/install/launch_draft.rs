//! The Install form's launch draft: the launch preset picker and the
//! custom environment variables the install review saves with the
//! profile.
//!
//! Parity oracle: React `InstallGamePanel.tsx` (`applyBundledPresetToDraft`,
//! `applySavedPresetToDraft`), `wizard/WizardPresetPicker.tsx` and
//! `CustomEnvironmentVariablesSection.tsx` (`idPrefix="install-env"`).
//! Classic keeps these on its draft `GameProfile`; the native install form
//! is a flat request, so this model holds the launch fields and the bridge
//! stamps them onto the reviewed profile's `launch` section (the merge
//! keeps the draft's launch, `mergeInstallGameResultIntoDraft`).
//!
//! All state is runtime-only; it is written only by the review's save.

use std::collections::BTreeMap;

use crate::error::ServiceError;
use crate::launch::options::environment::{EnvDraftEffect, EnvDraftIntent, EnvVarRecord};
use crate::launch::options::optimizations::presets::{bundled_key, BUNDLED_PRESET_KEY_PREFIX};
use crate::launch::options::{BundledPreset, EnvironmentDraft, PresetChoice, PresetMenu};
use crate::ViewModel;

/// Classic's section title.
pub const PRESET_SECTION_TITLE: &str = "Launch Preset";
/// Classic's select label.
pub const PRESET_LABEL: &str = "Preset";
/// Help when at least one preset is listed.
pub const PRESET_HELP: &str = "Optional. Apply a built-in or saved launch optimization preset before saving. You can change this later from the Launch page.";
/// Help when no preset is listed.
pub const PRESET_HELP_EMPTY: &str = "No launch optimization presets are available. You can configure presets later from the Launch page.";

/// The launch fields the review stamps onto the saved profile.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InstallLaunch {
    /// `launch.active_preset` (empty: none).
    pub active_preset: String,
    /// `launch.optimizations.enabled_option_ids`.
    pub enabled_option_ids: Vec<String>,
    /// `launch.presets`: key to enabled option ids.
    pub presets: BTreeMap<String, Vec<String>>,
    /// `launch.custom_env_vars` (the table's last valid record).
    pub custom_env_vars: EnvVarRecord,
}

/// The Install form's launch draft.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallLaunchModel {
    bundled: Vec<BundledPreset>,
    launch: InstallLaunch,
    env: EnvironmentDraft,
}

impl Default for InstallLaunchModel {
    fn default() -> Self {
        Self::new()
    }
}

/// Inputs of [`InstallLaunchModel`].
#[derive(Debug, Clone, PartialEq)]
pub enum InstallLaunchIntent {
    /// The page mounted: load the bundled presets.
    Mount,
    /// The bundled catalog answered. A failure leaves the catalog empty
    /// (Classic's context falls back to `[]`).
    BundledLoaded(Result<Vec<BundledPreset>, ServiceError>),
    /// A preset select value was picked.
    ChoosePreset(String),
    /// An edit of the environment table.
    Env(EnvDraftIntent),
    /// The install form was reset (Classic `createDefaultProfile`).
    Reset,
}

/// What the model asks its host to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallLaunchEffect {
    /// Fetch the bundled optimization presets.
    LoadBundledPresets,
}

impl InstallLaunchModel {
    /// An empty draft with no catalog.
    #[must_use]
    pub fn new() -> Self {
        Self {
            bundled: Vec::new(),
            launch: InstallLaunch::default(),
            env: EnvironmentDraft::empty(),
        }
    }

    /// The launch fields the review saves.
    #[must_use]
    pub fn launch(&self) -> &InstallLaunch {
        &self.launch
    }

    /// The environment table's rows and validation.
    #[must_use]
    pub fn env(&self) -> &EnvironmentDraft {
        &self.env
    }

    /// The preset select (Classic `WizardPresetPicker`): built-in presets,
    /// then saved names (keys under `bundled/` left out), with the active
    /// key selected only when listed.
    #[must_use]
    pub fn preset_menu(&self) -> PresetMenu {
        PresetMenu::new(
            &self.bundled,
            self.launch
                .presets
                .keys()
                .map(String::as_str)
                .filter(|key| !key.starts_with(BUNDLED_PRESET_KEY_PREFIX)),
            &self.launch.active_preset,
        )
    }

    /// The help under the select.
    #[must_use]
    pub fn preset_help(&self) -> &'static str {
        if self.preset_menu().is_empty() {
            PRESET_HELP_EMPTY
        } else {
            PRESET_HELP
        }
    }

    fn choose(&mut self, value: &str) {
        match PresetChoice::of(value, &self.bundled) {
            PresetChoice::Bundled(id) => {
                let Some(preset) = self.bundled.iter().find(|p| p.preset_id == id) else {
                    return;
                };
                let ids = preset.enabled_option_ids.clone();
                let key = bundled_key(&preset.preset_id);
                self.launch.enabled_option_ids = ids.clone();
                self.launch.presets.insert(key.clone(), ids);
                self.launch.active_preset = key;
            }
            PresetChoice::Saved(name) => {
                let name = name.trim();
                if name.is_empty() {
                    return;
                }
                let Some(ids) = self.launch.presets.get(name).cloned() else {
                    return;
                };
                self.launch.enabled_option_ids = ids;
                self.launch.active_preset = name.to_owned();
            }
        }
    }
}

impl ViewModel for InstallLaunchModel {
    type Intent = InstallLaunchIntent;
    type Effect = InstallLaunchEffect;

    fn reduce(&mut self, intent: InstallLaunchIntent) -> Vec<InstallLaunchEffect> {
        match intent {
            InstallLaunchIntent::Mount => return vec![InstallLaunchEffect::LoadBundledPresets],
            InstallLaunchIntent::BundledLoaded(result) => {
                self.bundled = result.unwrap_or_default();
            }
            InstallLaunchIntent::ChoosePreset(value) => self.choose(&value),
            InstallLaunchIntent::Env(edit) => {
                for effect in self.env.reduce(edit) {
                    let EnvDraftEffect::UpdateRecord(record) = effect;
                    self.launch.custom_env_vars = record;
                }
            }
            InstallLaunchIntent::Reset => {
                self.launch = InstallLaunch::default();
                self.env = EnvironmentDraft::empty();
            }
        }
        Vec::new()
    }
}

#[cfg(test)]
mod tests;
