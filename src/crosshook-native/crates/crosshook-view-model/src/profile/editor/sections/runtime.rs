//! Runtime section: runner method and its runtime fields
//! (`RunnerMethodSection.tsx`, `RuntimeSection.tsx`,
//! `LauncherMetadataFields.tsx`).
//!
//! Both the `steam.*` and `runtime.*` values are kept whatever the method:
//! Classic never clears the inactive method's fields, and neither does the
//! native editor.

use super::super::fields::ProfileField;
use crate::launch::LaunchMethod;

/// Per-profile umu runner override (`runtime.umu_preference`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UmuPreference {
    /// `auto`
    Auto,
    /// `umu`
    Umu,
    /// `proton`
    Proton,
}

impl UmuPreference {
    /// Every value, in Classic's option order.
    pub const ALL: &'static [Self] = &[Self::Auto, Self::Umu, Self::Proton];

    /// Backend value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Umu => "umu",
            Self::Proton => "proton",
        }
    }

    /// Option label of an explicit override.
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Umu => "Umu (umu-launcher)",
            Self::Proton => "Proton (direct)",
        }
    }

    /// Label of the "inherit" option when the global default is `global`.
    pub fn inherit_label(global: Self) -> String {
        format!("Use global default ({})", global.as_str())
    }
}

/// Runtime values as the inputs hold them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeDraft {
    /// `launch.method`.
    pub launch_method: LaunchMethod,
    /// `steam.app_id`.
    pub steam_app_id: String,
    /// `steam.compatdata_path`.
    pub steam_compatdata_path: String,
    /// `steam.launcher.display_name`.
    pub launcher_display_name: String,
    /// `steam.proton_path`.
    pub steam_proton_path: String,
    /// `runtime.prefix_path`.
    pub prefix_path: String,
    /// `runtime.steam_app_id`.
    pub runtime_steam_app_id: String,
    /// `runtime.umu_store`.
    pub umu_store: String,
    /// `runtime.umu_codename`.
    pub umu_codename: String,
    /// `runtime.working_directory`.
    pub working_directory: String,
    /// `runtime.umu_preference`; `None` inherits the global default.
    pub umu_preference: Option<UmuPreference>,
    /// `runtime.proton_path`.
    pub runtime_proton_path: String,
    /// `runtime.umu_game_id`: the umu `GAMEID` override, as loaded. Not an
    /// editable field (no [`ProfileField`]); the editor only reads it to
    /// resolve the umu app id ([`RuntimeDraft::umu_app_id`]) and writes it
    /// back unchanged.
    pub umu_game_id: String,
}

impl Default for RuntimeDraft {
    /// Classic `createEmptyProfile`: `proton_run` and every path empty.
    fn default() -> Self {
        Self {
            launch_method: LaunchMethod::ProtonRun,
            steam_app_id: String::new(),
            steam_compatdata_path: String::new(),
            launcher_display_name: String::new(),
            steam_proton_path: String::new(),
            prefix_path: String::new(),
            runtime_steam_app_id: String::new(),
            umu_store: String::new(),
            umu_codename: String::new(),
            working_directory: String::new(),
            umu_preference: None,
            runtime_proton_path: String::new(),
            umu_game_id: String::new(),
        }
    }
}

impl RuntimeDraft {
    /// Text of `field`, or `None` when it is not a runtime text field.
    pub fn text(&self, field: ProfileField) -> Option<&str> {
        Some(match field {
            ProfileField::SteamAppId => &self.steam_app_id,
            ProfileField::SteamCompatdataPath => &self.steam_compatdata_path,
            ProfileField::LauncherDisplayName => &self.launcher_display_name,
            ProfileField::SteamProtonPath => &self.steam_proton_path,
            ProfileField::RuntimePrefixPath => &self.prefix_path,
            ProfileField::RuntimeSteamAppId => &self.runtime_steam_app_id,
            ProfileField::UmuStore => &self.umu_store,
            ProfileField::UmuCodename => &self.umu_codename,
            ProfileField::WorkingDirectory => &self.working_directory,
            ProfileField::RuntimeProtonPath => &self.runtime_proton_path,
            _ => return None,
        })
    }

    /// Mutable text of `field`, or `None` when it is not a runtime text field.
    pub fn text_mut(&mut self, field: ProfileField) -> Option<&mut String> {
        Some(match field {
            ProfileField::SteamAppId => &mut self.steam_app_id,
            ProfileField::SteamCompatdataPath => &mut self.steam_compatdata_path,
            ProfileField::LauncherDisplayName => &mut self.launcher_display_name,
            ProfileField::SteamProtonPath => &mut self.steam_proton_path,
            ProfileField::RuntimePrefixPath => &mut self.prefix_path,
            ProfileField::RuntimeSteamAppId => &mut self.runtime_steam_app_id,
            ProfileField::UmuStore => &mut self.umu_store,
            ProfileField::UmuCodename => &mut self.umu_codename,
            ProfileField::WorkingDirectory => &mut self.working_directory,
            ProfileField::RuntimeProtonPath => &mut self.runtime_proton_path,
            _ => return None,
        })
    }

    /// The Proton path field the active method edits (`None` for native).
    pub fn proton_field(&self) -> Option<ProfileField> {
        match self.launch_method {
            LaunchMethod::SteamApplaunch => Some(ProfileField::SteamProtonPath),
            LaunchMethod::ProtonRun => Some(ProfileField::RuntimeProtonPath),
            LaunchMethod::Native => None,
        }
    }

    /// The active method's art app id. Proton Run and native use the runtime
    /// Steam App ID so a retained Steam-only id cannot fetch the wrong game;
    /// Steam launch keeps Classic's Steam-then-runtime fallback.
    pub fn art_app_id(&self) -> &str {
        match self.launch_method {
            LaunchMethod::ProtonRun | LaunchMethod::Native => self.runtime_steam_app_id.trim(),
            LaunchMethod::SteamApplaunch => match self.steam_app_id.trim() {
                "" => self.runtime_steam_app_id.trim(),
                id => id,
            },
        }
    }

    /// The app id the umu coverage check looks up (Classic
    /// `resolveUmuAppId`): the trimmed `runtime.umu_game_id`, else
    /// `steam.app_id`, else `runtime.steam_app_id`; empty when all are.
    pub fn umu_app_id(&self) -> &str {
        [
            self.umu_game_id.as_str(),
            &self.steam_app_id,
            &self.runtime_steam_app_id,
        ]
        .into_iter()
        .map(str::trim)
        .find(|id| !id.is_empty())
        .unwrap_or("")
    }

    /// The raw app id of the game metadata lookup (Classic `resolveArtAppId`):
    /// the trimmed `steam.app_id`, else `runtime.steam_app_id`. Unlike
    /// [`Self::art_app_id`] it does not depend on the method; the metadata
    /// lookup keeps it only when it is ASCII digits
    /// ([`super::super::normalize_app_id`]).
    pub fn metadata_app_id(&self) -> &str {
        match self.steam_app_id.trim() {
            "" => self.runtime_steam_app_id.trim(),
            id => id,
        }
    }
}

/// The Steam client root inside a compatdata path (Classic
/// `deriveSteamClientInstallPath`): the part before `/steamapps/compatdata/`
/// after trimming and turning `\` into `/`; empty when absent.
pub fn steam_client_install_path(compatdata_path: &str) -> String {
    const MARKER: &str = "/steamapps/compatdata/";
    let normalized = compatdata_path.trim().replace('\\', "/");
    normalized
        .find(MARKER)
        .map(|index| normalized[..index].to_owned())
        .unwrap_or_default()
}
