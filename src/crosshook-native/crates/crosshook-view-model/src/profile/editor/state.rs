//! The editor's form value ([`ProfileDraft`]) and the data the backend
//! supplies around it (detected Proton installs, the trainer type catalog,
//! the global umu default, the existing profile names).

use super::fields::{ProfileField, ALL_FIELDS};
use super::sections::{IdentityDraft, MediaDraft, RuntimeDraft, TrainerDraft, UmuPreference};
use super::validation;
use crate::form::FormModel;

/// Every editable value of the profile editor, grouped by section.
///
/// [`ProfileDraft::default`] is Classic's `createEmptyProfile` as the editor
/// shows it: `proton_run`, trainer type `unknown`, `source_directory`
/// loading, network isolation on, everything else empty.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProfileDraft {
    /// Name, game name, executable.
    pub identity: IdentityDraft,
    /// Runner method and runtime fields.
    pub runtime: RuntimeDraft,
    /// Trainer fields.
    pub trainer: TrainerDraft,
    /// Art paths and launcher icon.
    pub media: MediaDraft,
}

impl ProfileDraft {
    /// Text of a text field (see [`ProfileField::is_text`]); `None` otherwise.
    pub fn text(&self, field: ProfileField) -> Option<&str> {
        self.identity
            .text(field)
            .or_else(|| self.runtime.text(field))
            .or_else(|| self.trainer.text(field))
            .or_else(|| self.media.text(field))
    }

    /// Mutable text of a text field; `None` otherwise.
    pub fn text_mut(&mut self, field: ProfileField) -> Option<&mut String> {
        let Self {
            identity,
            runtime,
            trainer,
            media,
        } = self;
        identity
            .text_mut(field)
            .or_else(|| runtime.text_mut(field))
            .or_else(|| trainer.text_mut(field))
            .or_else(|| media.text_mut(field))
    }
}

impl ProfileDraft {
    /// Copies `field`'s value from `source`.
    pub fn copy_field(&mut self, source: &Self, field: ProfileField) {
        if field.is_text() {
            if let (Some(to), Some(from)) = (self.text_mut(field), source.text(field)) {
                from.clone_into(to);
            }
            return;
        }
        let (r, t) = (&source.runtime, &source.trainer);
        match field {
            ProfileField::LaunchMethod => self.runtime.launch_method = r.launch_method,
            ProfileField::UmuPreference => self.runtime.umu_preference = r.umu_preference,
            ProfileField::TrainerType => self.trainer.trainer_type.clone_from(&t.trainer_type),
            ProfileField::TrainerLoadingMode => self.trainer.loading_mode = t.loading_mode,
            ProfileField::PrefixDependencies => self
                .trainer
                .required_protontricks
                .clone_from(&t.required_protontricks),
            ProfileField::NetworkIsolation => self.trainer.network_isolation = t.network_isolation,
            ProfileField::TrainerGamescope => self.trainer.gamescope.clone_from(&t.gamescope),
            _ => unreachable!("text fields are copied above"),
        }
    }
}

impl FormModel for ProfileDraft {
    type Field = ProfileField;

    const FIELDS: &'static [ProfileField] = ALL_FIELDS;

    fn field_id(field: ProfileField) -> &'static str {
        field.id()
    }

    fn field_changed(&self, other: &Self, field: ProfileField) -> bool {
        if field.is_text() {
            return self.text(field) != other.text(field);
        }
        let (a, b) = (&self.runtime, &other.runtime);
        let (t, u) = (&self.trainer, &other.trainer);
        match field {
            ProfileField::LaunchMethod => a.launch_method != b.launch_method,
            ProfileField::UmuPreference => a.umu_preference != b.umu_preference,
            ProfileField::TrainerType => t.trainer_type != u.trainer_type,
            ProfileField::TrainerLoadingMode => t.loading_mode != u.loading_mode,
            ProfileField::PrefixDependencies => t.required_protontricks != u.required_protontricks,
            ProfileField::NetworkIsolation => t.network_isolation != u.network_isolation,
            ProfileField::TrainerGamescope => t.gamescope != u.gamescope,
            _ => unreachable!("text fields are compared above"),
        }
    }

    fn validate(&self) -> Vec<(ProfileField, &'static str)> {
        validation::blocking_errors(self)
    }
}

/// A detected Proton install offered by the Proton Path select.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtonInstallOption {
    /// Display name (may be empty).
    pub name: String,
    /// Path written into the field.
    pub path: String,
    /// Shipped by Steam (as opposed to a custom compat tool).
    pub is_official: bool,
}

/// Sorts installs like Classic `useProtonInstalls`: official first, then by
/// name, then by path. Names compare case-insensitively with ties broken by
/// the exact text (an ASCII approximation of `localeCompare`).
pub fn sort_proton_installs(installs: &mut [ProtonInstallOption]) {
    installs.sort_by(|a, b| {
        b.is_official
            .cmp(&a.is_official)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.path.cmp(&b.path))
    });
}

/// Option labels for `installs` (Classic `formatProtonInstallLabel`): the
/// trimmed name (`Unnamed Proton install` when blank), suffixed with
/// ` (Steam)` or ` (Custom)` when another install shares it.
pub fn proton_install_labels(installs: &[ProtonInstallOption]) -> Vec<String> {
    let base = |install: &ProtonInstallOption| match install.name.trim() {
        "" => "Unnamed Proton install".to_owned(),
        name => name.to_owned(),
    };
    let bases: Vec<String> = installs.iter().map(base).collect();
    installs
        .iter()
        .zip(&bases)
        .map(|(install, label)| {
            if bases.iter().filter(|other| *other == label).count() <= 1 {
                label.clone()
            } else {
                let source = if install.is_official {
                    "Steam"
                } else {
                    "Custom"
                };
                format!("{label} ({source})")
            }
        })
        .collect()
}

/// One entry of the trainer type catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrainerTypeOption {
    /// Catalog id stored in `trainer.trainer_type`.
    pub id: String,
    /// Option label.
    pub display_name: String,
    /// The trainer needs network access, so isolation is forced off.
    pub requires_network: bool,
}

impl TrainerTypeOption {
    /// The fallback catalog Classic shows until the real one loads.
    pub fn fallback() -> Vec<Self> {
        vec![Self {
            id: super::sections::trainer::UNKNOWN_TRAINER_TYPE.to_owned(),
            display_name: "Unknown".to_owned(),
            requires_network: false,
        }]
    }
}

/// Backend data the editor needs once per mount.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorContext {
    /// Explicit Steam client root override, when the host supplies one.
    /// Discovered defaults stay in the backend resolver.
    pub configured_steam_client_install_path: String,
    /// The backend's discovered default, used to invalidate cached lookups on refresh.
    pub discovered_steam_client_path: String,
    /// Trainer type catalog; empty when it failed to load.
    pub trainer_types: Vec<TrainerTypeOption>,
    /// Why the trainer type catalog failed to load, if it did (sanitized).
    pub trainer_types_error: Option<String>,
    /// App-wide umu preference from `settings.toml`.
    pub global_umu_preference: UmuPreference,
    /// Offline mode is on: art fetch serves the local cache only.
    pub offline_mode: bool,
    /// A SteamGridDB API key is configured. Only its presence crosses into
    /// the view-model; the key itself never does.
    pub has_steamgriddb_api_key: bool,
    /// Names of the existing profiles, verbatim and in the backend's order,
    /// for the Profile Name suggestions (Classic's `datalist`). Loaded once
    /// with the rest of the context; empty when none could be listed.
    pub profile_names: Vec<String>,
}

/// Raw inputs for backend Steam client path resolution.
///
/// The view-model keeps these as data so it remains filesystem-free. Ports
/// resolve them through `crosshook_core::steam::resolve_steam_client_install_path`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SteamClientPathInput {
    /// Profile `steam.compatdata_path`, possibly blank or incomplete.
    pub compatdata_path: String,
    /// Explicit client root override, possibly blank.
    pub configured_default: String,
}

impl SteamClientPathInput {
    /// Whether the editor has any user/profile path input for an install action.
    #[must_use]
    pub fn has_path_hint(&self) -> bool {
        !self.configured_default.trim().is_empty() || !self.compatdata_path.trim().is_empty()
    }
}
