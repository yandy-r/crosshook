//! Exported launcher files shared between profiles.
//!
//! Launcher paths derive only from profile fields (launcher name, App ID,
//! trainer path) and the Steam library location, never from the profile
//! name. Two profiles can therefore resolve to the same files: a duplicate
//! and its source do until one of them is renamed or edited (YAN-1526), and so
//! do launcher names with the same slug, like `Test 1` and `Test-1` (YAN-1582).
//! Profile delete and rename keep any launcher file another profile still
//! resolves to, and the delete preview does not list it.

use std::collections::HashSet;

use crosshook_core::export::launcher::{derive_launcher_name, export_method};
use crosshook_core::export::{launcher_file_paths, LauncherInfo};
use crosshook_core::profile::{GameProfile, ProfileStore, ProfileStoreError};
use crosshook_core::steam::steam_library_root_from_compatdata;

const STEAM_ROOT_SUFFIXES: [&str; 2] = ["/.local/share/Steam", "/.steam/root"];

/// Script and desktop entry paths of one exported launcher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LauncherFilePaths {
    pub script_path: String,
    pub desktop_entry_path: String,
}

impl LauncherFilePaths {
    /// `true` when another profile resolves to either file.
    pub(crate) fn is_shared(&self, shared: &HashSet<String>) -> bool {
        shared.contains(&self.script_path) || shared.contains(&self.desktop_entry_path)
    }
}

/// Where a profile's launchers live: the Steam library root derived from its
/// compatdata path and the home directory owning it.
pub(crate) struct LauncherLocation {
    pub target_home_path: String,
    pub library_root: String,
}

impl LauncherLocation {
    pub(crate) fn for_profile(profile: &GameProfile) -> Self {
        let library_root = steam_library_root_from_compatdata(&profile.steam.compatdata_path);
        let target_home_path = home_owning_steam_root(&library_root);
        Self {
            target_home_path,
            library_root,
        }
    }

    /// Paths of the launcher exported for `profile` under `launcher_name`.
    pub(crate) fn paths(&self, profile: &GameProfile, launcher_name: &str) -> LauncherFilePaths {
        let (script_path, desktop_entry_path) = launcher_file_paths(
            launcher_name,
            &profile.steam.app_id,
            &profile.trainer.path,
            &self.target_home_path,
            &self.library_root,
        );
        LauncherFilePaths {
            script_path,
            desktop_entry_path,
        }
    }
}

/// Home directory owning `steam_client_install_path`, falling back to `$HOME`.
fn home_owning_steam_root(steam_client_install_path: &str) -> String {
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

/// The names a profile's launcher can be exported under: the export panel
/// uses `derive_launcher_name` (the launcher name, else the game name), and
/// re-export by slug passes the raw launcher name, which core resolves to the
/// trainer file stem when it is empty.
pub(crate) fn launcher_names(profile: &GameProfile) -> [String; 2] {
    [
        derive_launcher_name(profile),
        profile.steam.launcher.display_name.clone(),
    ]
}

/// Every launcher file path `profile` resolves to; empty for a profile export
/// never writes a launcher for (e.g. native).
pub(crate) fn profile_launcher_paths(profile: &GameProfile) -> Vec<LauncherFilePaths> {
    if export_method(profile).is_none() {
        return Vec::new();
    }
    let location = LauncherLocation::for_profile(profile);
    launcher_names(profile)
        .iter()
        .map(|name| location.paths(profile, name))
        .collect()
}

/// Launcher file paths that saved profiles other than `excluded` resolve to.
/// A profile that cannot be loaded claims nothing (it is logged).
///
/// # Errors
/// The profile directory cannot be listed; callers then keep every file.
pub(crate) fn launcher_paths_of_other_profiles(
    store: &ProfileStore,
    excluded: &[&str],
) -> Result<HashSet<String>, ProfileStoreError> {
    let mut shared = HashSet::new();
    for name in store.list()? {
        if excluded.contains(&name.as_str()) {
            continue;
        }
        let profile = match store.load(&name) {
            Ok(profile) => profile,
            Err(error) => {
                tracing::warn!(%error, profile_name = %name, "profile unreadable while checking shared launchers");
                continue;
            }
        };
        for paths in profile_launcher_paths(&profile) {
            shared.insert(paths.script_path);
            shared.insert(paths.desktop_entry_path);
        }
    }
    Ok(shared)
}

/// Clears the existence flags when the launcher profile delete would remove
/// (the one exported under `derive_launcher_name`, at the profile's cleanup
/// location) is one another saved profile resolves to, so delete keeps it. A
/// failed profile listing leaves `info` unchanged (it is logged).
pub(crate) fn hide_shared_launcher(
    profiles: &ProfileStore,
    name: &str,
    profile: &GameProfile,
    info: &mut LauncherInfo,
) {
    let shared = match launcher_paths_of_other_profiles(profiles, &[name]) {
        Ok(shared) => shared,
        Err(error) => {
            tracing::warn!(%error, profile_name = name, "listing profiles for shared launchers failed");
            return;
        }
    };
    let paths =
        LauncherLocation::for_profile(profile).paths(profile, &derive_launcher_name(profile));
    if paths.is_shared(&shared) {
        info.script_exists = false;
        info.desktop_entry_exists = false;
        info.is_stale = false;
    }
}
