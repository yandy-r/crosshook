use crosshook_core::profile::{GameProfile, ProfileStore};
use crosshook_core::steam::libraries::discover_steam_libraries;
use crosshook_core::steam::manifest::parse_manifest_full;
use crosshook_core::steam::{resolve_steam_client_install_paths, SteamLibrary};
use std::collections::HashMap;
use std::path::PathBuf;

use crate::services::steam::{library_roots_for_profile, steam_roots_for_profile};

fn manifest_build_id_from_libraries(libraries: &[SteamLibrary], app_id: &str) -> Option<String> {
    for library in libraries {
        let candidate = library
            .steamapps_path
            .join(format!("appmanifest_{app_id}.acf"));
        if candidate.is_file() {
            if let Ok(data) = parse_manifest_full(&candidate) {
                if !data.build_id.is_empty() {
                    return Some(data.build_id);
                }
            }
        }
    }
    None
}

/// Live Steam `buildid` from the installed app manifest for this profile's App ID.
pub(super) fn live_steam_build_id_for_profile(profile: &GameProfile) -> Option<String> {
    let app_id = profile.steam.app_id.trim();
    if app_id.is_empty() {
        return None;
    }
    let mut diagnostics = Vec::new();
    let steam_roots = steam_roots_for_profile(&profile.steam.compatdata_path, "", &mut diagnostics);
    let libraries = discover_steam_libraries(&steam_roots, &mut diagnostics);
    for entry in &diagnostics {
        tracing::debug!(entry, "health steam discovery diagnostic");
    }
    manifest_build_id_from_libraries(&libraries, app_id)
}

/// Resolve live build IDs for many profiles, running library discovery once per
/// distinct effective set of client and library roots.
pub(super) fn live_steam_build_ids_for_profiles(
    profile_store: &ProfileStore,
    profile_names: &[String],
) -> HashMap<String, Option<String>> {
    let profiles: Vec<_> = profile_names
        .iter()
        .filter_map(|name| {
            let profile = profile_store.load(name).ok()?;
            let app_id = profile.steam.app_id.trim();
            (!app_id.is_empty()).then(|| (name, app_id.to_owned(), profile.steam.compatdata_path))
        })
        .collect();
    let client_paths = resolve_steam_client_install_paths(
        profiles
            .iter()
            .map(|(_, _, compatdata)| compatdata.as_str()),
    );

    let mut by_steam_roots: HashMap<Vec<PathBuf>, Vec<(String, String)>> = HashMap::new();
    for ((name, app_id, compatdata), client_path) in profiles.into_iter().zip(client_paths) {
        let mut diagnostics = Vec::new();
        let steam_roots =
            library_roots_for_profile(&client_path, &compatdata, "", &mut diagnostics);
        for entry in &diagnostics {
            tracing::debug!(entry, "health batch Steam root diagnostic");
        }
        by_steam_roots
            .entry(steam_roots)
            .or_default()
            .push((name.clone(), app_id));
    }

    let mut out: HashMap<String, Option<String>> = HashMap::new();
    for (steam_roots, entries) in by_steam_roots {
        let mut diagnostics = Vec::new();
        let libraries = discover_steam_libraries(&steam_roots, &mut diagnostics);
        for entry in &diagnostics {
            tracing::debug!(entry, "health batch steam discovery diagnostic");
        }
        for (profile_name, app_id) in entries {
            out.insert(
                profile_name,
                manifest_build_id_from_libraries(&libraries, &app_id),
            );
        }
    }
    out
}

#[cfg(test)]
mod tests;
