use crate::profile::{resolve_launch_method, GameProfile};
use crate::settings::UmuPreference;

use super::types::SteamExternalLauncherExportRequest;

/// Resolves the profile's export method, including legacy profiles without
/// an explicit method. Native profiles do not support launcher export.
pub fn export_method(profile: &GameProfile) -> Option<&'static str> {
    match resolve_launch_method(profile) {
        "steam_applaunch" => Some("steam_applaunch"),
        "proton_run" => Some("proton_run"),
        _ => None,
    }
}

/// Builds a request for the export panel, re-export by slug, and freshness
/// checks. All three trim names, paths and IDs like Classic's export panel.
/// Pass the method resolved by [`export_method`] for this profile.
/// A blank profile name omits the metadata association from the request.
pub fn build_profile_request(
    profile: &GameProfile,
    profile_name: &str,
    method: &'static str,
    launcher_name: &str,
    steam_client_install_path: &str,
    target_home_path: &str,
    global_umu_preference: UmuPreference,
) -> SteamExternalLauncherExportRequest {
    let (prefix, proton) = if method == "steam_applaunch" {
        (&profile.steam.compatdata_path, &profile.steam.proton_path)
    } else {
        (&profile.runtime.prefix_path, &profile.runtime.proton_path)
    };
    let profile_name = profile_name.trim();
    SteamExternalLauncherExportRequest {
        method: method.to_owned(),
        launcher_name: launcher_name.trim().to_owned(),
        trainer_path: profile.trainer.path.trim().to_owned(),
        trainer_loading_mode: profile.trainer.loading_mode,
        launcher_icon_path: profile.steam.launcher.icon_path.trim().to_owned(),
        prefix_path: prefix.trim().to_owned(),
        proton_path: proton.trim().to_owned(),
        steam_app_id: profile.steam.app_id.trim().to_owned(),
        steam_client_install_path: steam_client_install_path.trim().to_owned(),
        target_home_path: target_home_path.trim().to_owned(),
        profile_name: (!profile_name.is_empty()).then(|| profile_name.to_owned()),
        runtime_steam_app_id: profile.runtime.steam_app_id.trim().to_owned(),
        umu_game_id: profile.runtime.umu_game_id.trim().to_owned(),
        umu_preference: profile
            .runtime
            .umu_preference
            .unwrap_or(global_umu_preference),
        network_isolation: profile.launch.network_isolation,
        gamescope: profile.launch.resolved_trainer_gamescope(),
        custom_env_vars: profile.launch.custom_env_vars.clone(),
    }
}
