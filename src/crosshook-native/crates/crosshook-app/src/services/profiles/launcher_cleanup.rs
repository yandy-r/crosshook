//! Best-effort exported-launcher cleanup for profile delete and rename
//! Deletion is confined to core's launcher
//! store, which only removes CrossHook-watermarked files, and never touches a
//! launcher another profile still resolves to (YAN-1526).

use std::collections::HashSet;

use crosshook_core::export::{delete_launcher_files, LauncherDeleteResult, LauncherStoreError};
use crosshook_core::profile::{GameProfile, ProfileStore};

use crate::services::launcher_export::export_method;
use crate::services::launcher_export::shared::{
    launcher_names, launcher_paths_of_other_profiles, LauncherFilePaths, LauncherLocation,
};

/// Skip reason reported for a launcher file another profile resolves to.
pub(super) const SHARED_LAUNCHER_REASON: &str = "Launcher is shared with another profile";

/// Launcher file paths of every saved profile except `excluded`, or `None`
/// (logged) when the profile directory cannot be listed, in which case
/// cleanup must not run.
pub(super) fn shared_launcher_paths(
    store: &ProfileStore,
    excluded: &[&str],
) -> Option<HashSet<String>> {
    match launcher_paths_of_other_profiles(store, excluded) {
        Ok(shared) => Some(shared),
        Err(error) => {
            tracing::warn!(%error, "listing profiles for shared launchers failed; launchers kept");
            None
        }
    }
}

/// Deletes the launcher files exported for `profile` under either name it can
/// be exported under (see `launcher_names`); the result reports a file as
/// deleted when either name removed it. A launcher whose script or desktop
/// entry path is in `shared` (another profile resolves to it, e.g. because both
/// launcher names map to the same slug) is kept whole, logged as a warning and
/// reported skipped. A profile export never writes a launcher for
/// (`export_method` is `None`, e.g. native) returns `Ok(None)`.
pub(super) fn cleanup_launchers_for_profile_delete(
    profile_name: &str,
    profile: &GameProfile,
    shared: &HashSet<String>,
) -> Result<Option<LauncherDeleteResult>, LauncherStoreError> {
    if export_method(profile).is_none() {
        tracing::debug!(
            profile_name,
            "skipping launcher cleanup for native profile delete"
        );
        return Ok(None);
    }

    let location = LauncherLocation::for_profile(profile);
    let delete_named = |launcher_name: &str| {
        let paths = location.paths(profile, launcher_name);
        if paths.is_shared(shared) {
            tracing::warn!(
                profile_name,
                launcher_name,
                "keeping launcher shared with another profile"
            );
            return Ok(shared_result(paths));
        }
        delete_launcher_files(
            launcher_name,
            &profile.steam.app_id,
            &profile.trainer.path,
            &location.target_home_path,
            &location.library_root,
        )
    };

    let [derived_name, display_name] = launcher_names(profile);
    let mut result = delete_named(&derived_name)?;
    if location.paths(profile, &display_name).script_path == result.script_path {
        return Ok(Some(result));
    }
    // The derived-name result stands even if the fallback fails, so rename
    // still learns a launcher was removed; the fallback error is only logged.
    match delete_named(&display_name) {
        Ok(fallback) => {
            result.script_deleted |= fallback.script_deleted;
            result.desktop_entry_deleted |= fallback.desktop_entry_deleted;
        }
        Err(error) => {
            tracing::warn!(%error, profile_name, "fallback launcher cleanup failed");
        }
    }
    Ok(Some(result))
}

fn shared_result(paths: LauncherFilePaths) -> LauncherDeleteResult {
    LauncherDeleteResult {
        script_path: paths.script_path,
        desktop_entry_path: paths.desktop_entry_path,
        script_skipped_reason: Some(SHARED_LAUNCHER_REASON.to_string()),
        desktop_entry_skipped_reason: Some(SHARED_LAUNCHER_REASON.to_string()),
        ..LauncherDeleteResult::default()
    }
}
