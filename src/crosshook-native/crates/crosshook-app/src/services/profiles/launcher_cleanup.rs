//! Best-effort exported-launcher cleanup for profile delete and rename
//! Deletion is confined to core's launcher
//! store, which only removes CrossHook-watermarked files.

use crosshook_core::export::{delete_launcher_files, LauncherDeleteResult, LauncherStoreError};
use crosshook_core::profile::GameProfile;
use crosshook_core::steam::steam_library_root_from_compatdata;

use crate::services::launcher_export::{derive_launcher_name, export_method};

const STEAM_ROOT_SUFFIXES: [&str; 2] = ["/.local/share/Steam", "/.steam/root"];

/// Home directory owning `steam_client_install_path`, falling back to `$HOME`.
pub(super) fn derive_target_home_path(steam_client_install_path: &str) -> String {
    let normalized = steam_client_install_path.trim().replace('\\', "/");

    for suffix in STEAM_ROOT_SUFFIXES {
        if let Some(home_path) = normalized.strip_suffix(suffix) {
            return home_path.to_string();
        }
    }

    match std::env::var("HOME") {
        Ok(home) if !home.is_empty() => home,
        _ => {
            tracing::warn!(
                "HOME is unset or empty and Steam client path did not match known patterns; derived home for launcher cleanup will be empty"
            );
            String::new()
        }
    }
}

/// Deletes the launcher files exported for `profile`, named as the export
/// names them (`derive_launcher_name`: the launcher name, else the game name).
/// A profile export never writes a launcher for (`export_method` is `None`,
/// e.g. native) returns `Ok(None)`.
pub(super) fn cleanup_launchers_for_profile_delete(
    profile_name: &str,
    profile: &GameProfile,
) -> Result<Option<LauncherDeleteResult>, LauncherStoreError> {
    if export_method(profile).is_none() {
        tracing::debug!(
            profile_name,
            "skipping launcher cleanup for native profile delete"
        );
        return Ok(None);
    }

    let library_root = steam_library_root_from_compatdata(&profile.steam.compatdata_path);
    let target_home_path = derive_target_home_path(&library_root);

    delete_launcher_files(
        &derive_launcher_name(profile),
        &profile.steam.app_id,
        &profile.trainer.path,
        &target_home_path,
        &library_root,
    )
    .map(Some)
}
