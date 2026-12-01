use crate::launch::request::{METHOD_NATIVE, METHOD_PROTON_RUN, METHOD_STEAM_APPLAUNCH};

use super::legacy::looks_like_windows_executable;
use super::profile::GameProfile;

pub fn resolve_launch_method(profile: &GameProfile) -> &str {
    let method = profile.launch.method.trim();

    if matches!(
        method,
        METHOD_STEAM_APPLAUNCH | METHOD_PROTON_RUN | METHOD_NATIVE
    ) {
        return method;
    }

    if profile.steam.enabled {
        return METHOD_STEAM_APPLAUNCH;
    }

    if looks_like_windows_executable(&profile.game.executable_path) {
        return METHOD_PROTON_RUN;
    }

    METHOD_NATIVE
}

/// Returns the method a trainer subprocess actually executes with.
///
/// Flatpak Steam profiles launch their trainer through the direct Proton
/// builder, so the trainer run is `proton_run`; elsewhere the profile's method
/// passes through. Unknown methods fold to `native`.
pub fn resolve_trainer_launch_method(profile_method: &str, is_flatpak: bool) -> &'static str {
    match profile_method.trim() {
        METHOD_STEAM_APPLAUNCH if is_flatpak => METHOD_PROTON_RUN,
        METHOD_STEAM_APPLAUNCH => METHOD_STEAM_APPLAUNCH,
        METHOD_PROTON_RUN => METHOD_PROTON_RUN,
        _ => METHOD_NATIVE,
    }
}

/// Returns the effective Steam App ID to use for art/metadata resolution.
///
/// Priority: `steam.app_id` (non-empty) → `runtime.steam_app_id`.
/// This field is media-only and does NOT affect how games launch.
pub fn resolve_art_app_id(profile: &GameProfile) -> &str {
    let steam = profile.steam.app_id.trim();
    if !steam.is_empty() {
        return steam;
    }
    profile.runtime.steam_app_id.trim()
}

/// Returns the active method's Steam App ID for native Hero/library display.
///
/// Proton Run and native profiles use `runtime.steam_app_id`, so a retained
/// Steam-only ID cannot select another game's art. Steam launch keeps the
/// priority `steam.app_id` (non-empty) → `runtime.steam_app_id`.
pub fn resolve_display_art_app_id(profile: &GameProfile) -> &str {
    let runtime = profile.runtime.steam_app_id.trim();
    match resolve_launch_method(profile) {
        METHOD_PROTON_RUN | METHOD_NATIVE => runtime,
        _ => {
            let steam = profile.steam.app_id.trim();
            if steam.is_empty() {
                runtime
            } else {
                steam
            }
        }
    }
}

pub use crate::steam::validate_steam_app_id;
