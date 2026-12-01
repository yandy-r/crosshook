//! Maps games found by the Steam library scan onto CrossHook profiles.
//!
//! Pure helpers only: building a `steam_applaunch` profile from an
//! [`InstalledSteamGame`], suggesting its profile name, and indexing existing
//! profiles by Steam App ID so callers can tell which games are already imported.
//! Persisting the profile is left to the caller.

use std::collections::HashMap;
use std::path::Path;

use crate::launch::request::METHOD_STEAM_APPLAUNCH;
use crate::profile::models::resolve_art_app_id;
use crate::profile::naming::slugify_profile_name;
use crate::profile::{GameProfile, ProfileStore};
use crate::steam::library_scan::InstalledSteamGame;

/// Builds a Steam profile for a scanned game.
///
/// Only the game identity, Steam section and launch method are set; the trainer
/// and runtime sections keep their defaults. A path the scan could not detect
/// becomes an empty string so the user can fill it in later.
pub fn build_steam_profile(game: &InstalledSteamGame) -> GameProfile {
    let mut profile = GameProfile::default();
    profile.game.name = game.name.clone();
    profile.game.executable_path = optional_path_to_string(game.executable_path.as_deref());
    profile.steam.enabled = true;
    profile.steam.app_id = game.app_id.clone();
    profile.steam.compatdata_path = game.compatdata_path.to_string_lossy().into_owned();
    profile.steam.proton_path = optional_path_to_string(game.proton_path.as_deref());
    profile.launch.method = METHOD_STEAM_APPLAUNCH.to_string();
    profile
}

/// Longest slug, in characters, used as a suggested profile name.
const MAX_SUGGESTED_NAME_CHARS: usize = 64;

/// Suggests a profile name for a scanned game: the slugified game name capped
/// at 64 characters, or `steam-<app_id>` when nothing alphanumeric remains.
pub fn suggested_profile_name(game: &InstalledSteamGame) -> String {
    let fallback = format!("steam-{}", game.app_id);
    let slug = slugify_profile_name(&game.name, &fallback);
    let capped: String = slug.chars().take(MAX_SUGGESTED_NAME_CHARS).collect();
    let capped = capped.trim_end_matches('-');
    if capped.is_empty() {
        fallback
    } else {
        capped.to_string()
    }
}

/// Maps each Steam App ID used by a stored profile to that profile's name.
///
/// The ID comes from `steam.app_id`, falling back to `runtime.steam_app_id`.
/// When several profiles share an ID the alphabetically first name wins, so the
/// result does not depend on directory listing order. Profiles that fail to load
/// are skipped; a failing listing yields an empty map.
pub fn profiles_by_steam_app_id(store: &ProfileStore) -> HashMap<String, String> {
    let names = match store.list() {
        Ok(names) => names,
        Err(error) => {
            tracing::warn!(
                error_kind = error_kind(&error),
                "could not list profiles to match Steam App IDs"
            );
            return HashMap::new();
        }
    };

    let mut by_app_id: HashMap<String, String> = HashMap::new();
    for name in names {
        let profile = match store.load(&name) {
            Ok(profile) => profile,
            Err(error) => {
                tracing::debug!(
                    error_kind = error_kind(&error),
                    "skipping unreadable profile while matching Steam App IDs"
                );
                continue;
            }
        };

        let app_id = resolve_art_app_id(&profile);
        if app_id.is_empty() {
            continue;
        }

        by_app_id
            .entry(app_id.to_string())
            .and_modify(|existing| {
                if name < *existing {
                    existing.clone_from(&name);
                }
            })
            .or_insert(name);
    }
    by_app_id
}

fn optional_path_to_string(path: Option<&Path>) -> String {
    path.map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Variant name of a store error, safe to log (the `Display` text can embed paths).
fn error_kind(error: &crate::profile::ProfileStoreError) -> &'static str {
    use crate::profile::ProfileStoreError as E;
    match error {
        E::InvalidName(_) => "invalid_name",
        E::NotFound(_) => "not_found",
        E::Io(_) => "io",
        E::TomlDe(_) => "toml_de",
        E::TomlSer(_) => "toml_ser",
        _ => "other",
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn sample_game() -> InstalledSteamGame {
        InstalledSteamGame {
            app_id: "1245620".to_string(),
            name: "ELDEN RING".to_string(),
            install_dir: PathBuf::from("/lib/steamapps/common/ELDEN RING"),
            library_path: PathBuf::from("/lib"),
            compatdata_path: PathBuf::from("/lib/steamapps/compatdata/1245620"),
            proton_path: Some(PathBuf::from("/steam/compatibilitytools.d/GE-Proton9")),
            executable_path: Some(PathBuf::from(
                "/lib/steamapps/common/ELDEN RING/Game/eldenring.exe",
            )),
        }
    }

    #[test]
    fn build_steam_profile_sets_every_mapped_field() {
        let profile = build_steam_profile(&sample_game());

        assert_eq!(profile.game.name, "ELDEN RING");
        assert_eq!(
            profile.game.executable_path,
            "/lib/steamapps/common/ELDEN RING/Game/eldenring.exe"
        );
        assert!(profile.steam.enabled);
        assert_eq!(profile.steam.app_id, "1245620");
        assert_eq!(
            profile.steam.compatdata_path,
            "/lib/steamapps/compatdata/1245620"
        );
        assert_eq!(
            profile.steam.proton_path,
            "/steam/compatibilitytools.d/GE-Proton9"
        );
        assert_eq!(profile.launch.method, "steam_applaunch");
    }

    #[test]
    fn build_steam_profile_leaves_other_sections_at_defaults() {
        let profile = build_steam_profile(&sample_game());
        let expected = GameProfile::default();

        assert_eq!(profile.trainer, expected.trainer);
        assert_eq!(profile.runtime, expected.runtime);
    }

    #[test]
    fn build_steam_profile_uses_empty_strings_for_undetected_paths() {
        let mut game = sample_game();
        game.executable_path = None;
        game.proton_path = None;

        let profile = build_steam_profile(&game);

        assert_eq!(profile.game.executable_path, "");
        assert_eq!(profile.steam.proton_path, "");
    }

    #[test]
    fn suggested_profile_name_slugifies_the_game_name() {
        assert_eq!(suggested_profile_name(&sample_game()), "elden-ring");
    }

    #[test]
    fn suggested_profile_name_falls_back_to_the_app_id() {
        let mut game = sample_game();
        game.name = "!!! ???".to_string();

        assert_eq!(suggested_profile_name(&game), "steam-1245620");
    }

    #[test]
    fn suggested_profile_name_caps_long_names_at_64_characters() {
        let mut game = sample_game();
        game.name = format!("{} {}", "a".repeat(63), "b".repeat(240));
        assert_eq!(suggested_profile_name(&game), "a".repeat(63));

        game.name = "é".repeat(300);
        assert_eq!(suggested_profile_name(&game), "é".repeat(64));
    }

    fn write_profile(store: &ProfileStore, name: &str, app_id: &str, runtime_app_id: &str) {
        let mut profile = GameProfile::default();
        profile.game.name = name.to_string();
        profile.steam.app_id = app_id.to_string();
        profile.runtime.steam_app_id = runtime_app_id.to_string();
        store
            .save_without_companion(name, &profile)
            .expect("save profile");
    }

    #[test]
    fn profiles_by_steam_app_id_indexes_steam_and_runtime_ids() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = ProfileStore::with_base_path(dir.path().to_path_buf());
        write_profile(&store, "steam-game", "111", "");
        write_profile(&store, "runtime-game", "", " 222 ");
        write_profile(&store, "no-id-game", "", "");
        std::fs::write(dir.path().join("broken.toml"), "this is = = not toml [")
            .expect("write broken profile");

        let map = profiles_by_steam_app_id(&store);

        assert_eq!(map.len(), 2);
        assert_eq!(map.get("111").map(String::as_str), Some("steam-game"));
        assert_eq!(map.get("222").map(String::as_str), Some("runtime-game"));
    }

    #[test]
    fn profiles_by_steam_app_id_keeps_the_alphabetically_first_name() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = ProfileStore::with_base_path(dir.path().to_path_buf());
        write_profile(&store, "b-game", "333", "");
        write_profile(&store, "a-game", "", "333");

        let map = profiles_by_steam_app_id(&store);

        assert_eq!(map.len(), 1);
        assert_eq!(map.get("333").map(String::as_str), Some("a-game"));
    }
}
