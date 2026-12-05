//! Launcher export from a saved profile (Classic `LauncherExport` panel):
//! the default launcher name, the export request and the read-only facts the
//! panel shows, plus the preview save.
//!
//! The request mirrors Classic `buildLauncherExportRequest` field by field
//! (every text trimmed, the prefix and Proton paths picked by method), so a
//! profile exports the same bytes as in Classic. One deliberate difference:
//! the trainer gamescope is the resolved one
//! (`LaunchSection::resolved_trainer_gamescope`), the configuration the
//! stale check and re-export by slug already use; Classic sent the raw
//! override, so a profile with only game gamescope exported a launcher that
//! read as stale at once.

use std::path::PathBuf;

use crosshook_core::export::SteamExternalLauncherExportRequest;
use crosshook_core::profile::{resolve_launch_method, GameProfile, TrainerLoadingMode};
use crosshook_core::settings::UmuPreference;

use super::settings::{umu_preference_for_write, umu_preference_or_auto};
use super::LauncherExportService;
use crate::services::export_target::{check_export_target, protected_roots, write_export};
use crate::services::run_blocking;
use crate::AppError;

/// Suffix CrossHook appends to the launcher title (Classic
/// `automaticLauncherSuffix`).
pub const AUTOMATIC_LAUNCHER_SUFFIX: &str = " - Trainer";

/// Which preview file to save.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewFile {
    /// The trainer launcher script (`.sh`).
    Script,
    /// The desktop entry (`.desktop`).
    DesktopEntry,
}

impl PreviewFile {
    /// The file extension the save dialog and the target check use.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Script => "sh",
            Self::DesktopEntry => "desktop",
        }
    }
}

/// What the export panel needs for one saved profile.
#[derive(Debug, Clone, PartialEq)]
pub struct ProfileLauncher {
    /// The export request for the launcher name asked for.
    pub request: SteamExternalLauncherExportRequest,
    /// The name the panel starts with and Reset restores.
    pub default_name: String,
    /// Read-only `(label, value)` facts (Classic metadata rows).
    pub facts: Vec<(&'static str, String)>,
    /// Whether the request has every input export needs (Classic `canExport`).
    pub can_export: bool,
}

/// Whether a profile launcher request is only shown or will be exported.
#[derive(Debug, Clone, Copy)]
enum SettingsUse {
    ReadOnly,
    Write,
}

fn trimmed(value: &str) -> &str {
    value.trim()
}

fn strip_suffix(value: &str) -> &str {
    let value = value.trim();
    value
        .strip_suffix(AUTOMATIC_LAUNCHER_SUFFIX)
        .map_or(value, str::trim_end)
}

/// Classic `deriveLauncherName`: the profile's launcher name without the
/// automatic suffix, else the game name, the trainer file stem, a Steam
/// placeholder, or `crosshook-trainer`.
pub fn derive_launcher_name(profile: &GameProfile) -> String {
    let explicit = strip_suffix(&profile.steam.launcher.display_name);
    if !explicit.is_empty() {
        return explicit.to_owned();
    }
    let game = trimmed(&profile.game.name);
    if !game.is_empty() {
        return game.to_owned();
    }
    let file = trimmed(&profile.trainer.path)
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default();
    // Classic `.replace(/\.[^.]+$/, '')`: drop a final `.ext` with at
    // least one character after the dot.
    let stem = match file.rfind('.') {
        Some(dot) if dot + 1 < file.len() => &file[..dot],
        _ => file,
    };
    let stem = strip_suffix(stem.trim());
    if !stem.is_empty() {
        return stem.to_owned();
    }
    let app_id = trimmed(&profile.steam.app_id);
    if !app_id.is_empty() {
        return format!("steam-{app_id}-trainer");
    }
    "crosshook-trainer".to_owned()
}

/// The export method of `profile`, or `None` for native profiles (no
/// launcher export, as in Classic).
pub fn export_method(profile: &GameProfile) -> Option<&'static str> {
    match resolve_launch_method(profile) {
        "steam_applaunch" => Some("steam_applaunch"),
        "proton_run" => Some("proton_run"),
        _ => None,
    }
}

/// Classic `buildLauncherExportRequest` for `method`.
pub fn build_profile_request(
    profile: &GameProfile,
    profile_name: &str,
    method: &'static str,
    launcher_name: &str,
    steam_client_install_path: &str,
    target_home_path: &str,
    global_umu_preference: UmuPreference,
) -> SteamExternalLauncherExportRequest {
    let steam = method == "steam_applaunch";
    let (prefix, proton) = if steam {
        (&profile.steam.compatdata_path, &profile.steam.proton_path)
    } else {
        (&profile.runtime.prefix_path, &profile.runtime.proton_path)
    };
    let profile_name = profile_name.trim();
    SteamExternalLauncherExportRequest {
        method: method.to_owned(),
        launcher_name: launcher_name.trim().to_owned(),
        trainer_path: trimmed(&profile.trainer.path).to_owned(),
        trainer_loading_mode: profile.trainer.loading_mode,
        launcher_icon_path: trimmed(&profile.steam.launcher.icon_path).to_owned(),
        prefix_path: trimmed(prefix).to_owned(),
        proton_path: trimmed(proton).to_owned(),
        steam_app_id: trimmed(&profile.steam.app_id).to_owned(),
        steam_client_install_path: steam_client_install_path.trim().to_owned(),
        target_home_path: target_home_path.trim().to_owned(),
        profile_name: (!profile_name.is_empty()).then(|| profile_name.to_owned()),
        runtime_steam_app_id: trimmed(&profile.runtime.steam_app_id).to_owned(),
        umu_game_id: trimmed(&profile.runtime.umu_game_id).to_owned(),
        umu_preference: profile
            .runtime
            .umu_preference
            .unwrap_or(global_umu_preference),
        network_isolation: profile.launch.network_isolation,
        gamescope: profile.launch.resolved_trainer_gamescope(),
        custom_env_vars: profile.launch.custom_env_vars.clone(),
    }
}

/// Classic `canExport` (without the in-flight check): trainer, prefix and
/// Proton paths, and a Steam App ID for `steam_applaunch`.
pub fn request_can_export(request: &SteamExternalLauncherExportRequest) -> bool {
    !request.trainer_path.is_empty()
        && !request.prefix_path.is_empty()
        && !request.proton_path.is_empty()
        && (request.method != "steam_applaunch" || !request.steam_app_id.is_empty())
}

fn loading_mode_label(mode: TrainerLoadingMode) -> &'static str {
    match mode {
        TrainerLoadingMode::SourceDirectory => "Run from current directory",
        TrainerLoadingMode::CopyToPrefix => "Copy into prefix",
    }
}

fn or_not_set(value: &str) -> String {
    let value = value.trim();
    if value.is_empty() {
        "Not set".to_owned()
    } else {
        value.to_owned()
    }
}

fn enabled(flag: bool) -> String {
    if flag { "Enabled" } else { "Disabled" }.to_owned()
}

/// Classic's metadata rows for `method`, in Classic order.
pub fn profile_facts(profile: &GameProfile, method: &str) -> Vec<(&'static str, String)> {
    let trainer = ("Trainer Path", or_not_set(&profile.trainer.path));
    let mode = (
        "Trainer Loading Mode",
        loading_mode_label(profile.trainer.loading_mode).to_owned(),
    );
    let isolation = (
        "Network Isolation",
        enabled(profile.launch.network_isolation),
    );
    let gamescope = (
        "Trainer Gamescope",
        // The configuration the launcher runs with (see the module docs).
        enabled(profile.launch.resolved_trainer_gamescope().enabled),
    );
    if method == "steam_applaunch" {
        vec![
            trainer,
            mode,
            ("Steam App ID", or_not_set(&profile.steam.app_id)),
            (
                "Compatdata Path",
                or_not_set(&profile.steam.compatdata_path),
            ),
            ("Proton Path", or_not_set(&profile.steam.proton_path)),
            isolation,
            gamescope,
        ]
    } else {
        vec![
            trainer,
            mode,
            ("Prefix Path", or_not_set(&profile.runtime.prefix_path)),
            ("Proton Path", or_not_set(&profile.runtime.proton_path)),
            isolation,
            gamescope,
            (
                "Working Directory",
                or_not_set(&profile.runtime.working_directory),
            ),
        ]
    }
}

impl LauncherExportService {
    /// The export panel's data for saved profile `name`: the request for
    /// `launcher_name` (the derived default when `None`), the default name,
    /// facts and whether export can run. `Ok(None)` for a native profile.
    /// For the panel's load, which writes nothing: a settings load failure
    /// falls back to `Auto` (see [the module docs](super)).
    pub async fn profile_launcher(
        &self,
        name: String,
        launcher_name: Option<String>,
        steam_client_install_path: String,
        target_home_path: String,
    ) -> Result<Option<ProfileLauncher>, AppError> {
        self.load_profile_launcher(
            name,
            launcher_name,
            steam_client_install_path,
            target_home_path,
            SettingsUse::ReadOnly,
        )
        .await
    }

    /// [`Self::profile_launcher`] for a request the caller will export or
    /// preview (a preview can be saved): a settings load failure is an error,
    /// so nothing is written with a guessed umu preference (see
    /// [the module docs](super)).
    pub async fn profile_launcher_for_export(
        &self,
        name: String,
        launcher_name: Option<String>,
        steam_client_install_path: String,
        target_home_path: String,
    ) -> Result<Option<ProfileLauncher>, AppError> {
        self.load_profile_launcher(
            name,
            launcher_name,
            steam_client_install_path,
            target_home_path,
            SettingsUse::Write,
        )
        .await
    }

    async fn load_profile_launcher(
        &self,
        name: String,
        launcher_name: Option<String>,
        steam_client_install_path: String,
        target_home_path: String,
        settings_use: SettingsUse,
    ) -> Result<Option<ProfileLauncher>, AppError> {
        let profiles = self.profiles.clone();
        let settings = self.settings.clone();
        run_blocking(move || {
            let profile = profiles.load(&name)?;
            let Some(method) = export_method(&profile) else {
                return Ok(None);
            };
            let global = match settings_use {
                SettingsUse::ReadOnly => umu_preference_or_auto(&settings, "profile_launcher"),
                SettingsUse::Write => umu_preference_for_write(&settings)?,
            };
            let default_name = derive_launcher_name(&profile);
            let launcher_name = launcher_name.unwrap_or_else(|| default_name.clone());
            let request = build_profile_request(
                &profile,
                &name,
                method,
                &launcher_name,
                &steam_client_install_path,
                &target_home_path,
                global,
            );
            Ok(Some(ProfileLauncher {
                can_export: request_can_export(&request),
                facts: profile_facts(&profile, method),
                default_name,
                request,
            }))
        })
        .await
    }

    /// Writes preview `contents` to the user-chosen `path` (from the portal
    /// save dialog): the path must be absolute, end in the file's extension
    /// and lie outside CrossHook's own folders; its folder is resolved
    /// (normalized) and an existing entry must be a regular file, replaced
    /// only when `replace` says the chooser authorized it. Atomic. Returns
    /// the normalized path written.
    pub async fn save_preview(
        &self,
        file: PreviewFile,
        path: PathBuf,
        contents: String,
        replace: bool,
    ) -> Result<PathBuf, AppError> {
        let roots = protected_roots(&[&self.profiles.base_path, &self.settings.base_path]);
        run_blocking(move || {
            let target = check_export_target(&roots, &path, file.extension())?;
            write_export(&target, contents.as_bytes(), replace)?;
            Ok(target)
        })
        .await
    }
}
