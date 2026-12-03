//! The Steam app a `proton_run` launch belongs to, as the game and trainer
//! processes see it.
//!
//! Games built on the Steam API read `SteamAppId`/`SteamGameId` when they ship
//! no `steam_appid.txt`; without one they exit at once (YAN-2828). Direct
//! Proton also reads `STEAM_COMPAT_APP_ID`. umu-run (1.4.4, `umu_run.py`
//! `set_env`) overwrites `SteamAppId`/`SteamGameId` from `GAMEID` and derives a
//! non-zero app ID only from a `umu-<id>` GAMEID, so the umu path gets that
//! form, built from a custom `SteamAppId` when the profile sets one.
//!
//! Protonfixes: GE-Proton and UMU-Proton run umu-protonfixes, which picks the
//! fix module from `UMU_ID` (umu-run sets it to `GAMEID`), else `SteamAppId`.
//! A `umu-<id>` GAMEID loads `gamefixes-umu/umu-<id>`, which exists for only a
//! few Steam games; a bare numeric GAMEID loads `gamefixes-steam/<id>` but makes
//! umu-run export app ID `0`, which stops games like God of War Ragnarök
//! starting. umu-launcher 1.4.4 has no GAMEID/`STORE` pair that gives both, so
//! under umu preference `auto` a Steam game in a Steam compatdata prefix runs
//! on direct Proton when its Proton ships protonfixes (see
//! [`direct_proton_steam_app_id`] and [`proton_ships_protonfixes`]):
//! protonfixes then reads the numeric `SteamAppId` and loads the Steam fix
//! (YAN-2841). Valve Proton has no protonfixes and keeps umu-run.

use std::collections::BTreeMap;
use std::path::Path;

use crate::launch::LaunchRequest;
use crate::platform::normalized_path_is_dir_on_host;
use crate::steam::{is_steam_compatdata_prefix, validate_steam_app_id};

/// Environment keys that carry the Steam app ID to the game and to Proton.
pub const STEAM_APP_ID_ENV_KEYS: [&str; 3] = ["SteamAppId", "SteamGameId", "STEAM_COMPAT_APP_ID"];

/// The Steam app ID of a launch: `steam.app_id`, else `runtime.steam_app_id`
/// (the precedence the umu GAMEID resolver uses).
///
/// Only a valid, non-zero Steam app ID counts (1–12 ASCII digits); anything
/// else is treated as no app ID, so a bad profile value never reaches the game.
pub fn launch_steam_app_id(request: &LaunchRequest) -> Option<&str> {
    pick_steam_app_id(&request.steam.app_id, &request.runtime.steam_app_id)
}

/// `steam_section` if set, else `runtime_field`, kept only when usable (see
/// [`is_usable_steam_app_id`]). A set but unusable `steam_section` does not
/// fall back.
pub fn pick_steam_app_id<'a>(steam_section: &'a str, runtime_field: &'a str) -> Option<&'a str> {
    let steam = steam_section.trim();
    let id = if steam.is_empty() {
        runtime_field.trim()
    } else {
        steam
    };
    is_usable_steam_app_id(id).then_some(id)
}

/// `true` for a non-empty, non-zero Steam app ID of 1–12 ASCII digits.
pub fn is_usable_steam_app_id(id: &str) -> bool {
    !id.is_empty() && validate_steam_app_id(id).is_ok() && id.bytes().any(|b| b != b'0')
}

/// The umu GAMEID that maps to a Steam app: `umu-<app id>`. A bare numeric
/// GAMEID makes umu-run export app ID `0`.
pub fn umu_game_id_for_steam_app_id(app_id: &str) -> String {
    format!("umu-{app_id}")
}

/// A usable `SteamAppId` the user set in the profile's custom env vars.
pub fn custom_steam_app_id(custom_env_vars: &BTreeMap<String, String>) -> Option<&str> {
    custom_env_vars
        .get("SteamAppId")
        .map(|id| id.trim())
        .filter(|id| is_usable_steam_app_id(id))
}

/// The Steam app ID that makes umu preference `auto` choose direct Proton, if
/// any (YAN-2841).
///
/// `Some` when the launch has a usable Steam app ID (a custom `SteamAppId`
/// when the profile sets one, else `app_id`), its prefix is Steam-managed (`…/compatdata/<id>` or its
/// `pfx`), and the profile asks for no particular umu GAMEID (an explicit
/// `runtime.umu_game_id` or a custom `GAMEID`). Such a game keeps both its app
/// ID and its `gamefixes-steam/<id>` protonfix only on direct Proton.
pub fn direct_proton_steam_app_id<'a>(
    app_id: Option<&'a str>,
    prefix_path: &str,
    umu_game_id: &str,
    custom_env_vars: &'a BTreeMap<String, String>,
) -> Option<&'a str> {
    if !umu_game_id.trim().is_empty() || custom_env_vars.contains_key("GAMEID") {
        return None;
    }
    let prefix_path = prefix_path.trim();
    if prefix_path.is_empty() || !is_steam_compatdata_prefix(Path::new(prefix_path)) {
        return None;
    }
    // A custom `SteamAppId` is what the game sees, so it decides alone: an
    // unusable one gives protonfixes no Steam fix to load.
    if custom_env_vars.contains_key("SteamAppId") {
        return custom_steam_app_id(custom_env_vars);
    }
    app_id
}

/// `true` when the Proton build at `proton_path` (its `proton` script) ships
/// protonfixes, as GE-Proton and UMU-Proton do: a `protonfixes` directory
/// next to the script. Checked on the host under Flatpak.
pub fn proton_ships_protonfixes(proton_path: &str) -> bool {
    Path::new(proton_path.trim())
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .is_some_and(|dir| {
            normalized_path_is_dir_on_host(&dir.join("protonfixes").to_string_lossy())
        })
}

/// Exports the launch's Steam app ID (see [`launch_steam_app_id`]) as
/// [`STEAM_APP_ID_ENV_KEYS`]; does nothing when there is none.
///
/// Callers apply `custom_env_vars` afterwards, so a user value still wins.
pub fn merge_steam_app_id_into_map(map: &mut BTreeMap<String, String>, request: &LaunchRequest) {
    let Some(app_id) = launch_steam_app_id(request) else {
        return;
    };
    for key in STEAM_APP_ID_ENV_KEYS {
        map.insert(key.to_string(), app_id.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(steam: &str, runtime: &str) -> LaunchRequest {
        let mut request = LaunchRequest::default();
        request.steam.app_id = steam.to_string();
        request.runtime.steam_app_id = runtime.to_string();
        request
    }

    #[test]
    fn steam_section_wins_over_runtime_field() {
        assert_eq!(launch_steam_app_id(&request("70", "999")), Some("70"));
        assert_eq!(launch_steam_app_id(&request("  ", " 999 ")), Some("999"));
        assert_eq!(launch_steam_app_id(&request("", "")), None);
    }

    #[test]
    fn invalid_steam_section_does_not_fall_back_to_runtime_field() {
        assert_eq!(launch_steam_app_id(&request("12a", "999")), None);
    }

    #[test]
    fn rejects_zero_non_digit_and_overlong_ids() {
        for id in ["0", "000", "12a", "-1", "1 2", "1234567890123", "١٢"] {
            assert!(!is_usable_steam_app_id(id), "{id:?}");
        }
        for id in ["1", "070", "2322010", "123456789012"] {
            assert!(is_usable_steam_app_id(id), "{id:?}");
        }
    }

    #[test]
    fn umu_game_id_uses_the_umu_prefix() {
        assert_eq!(umu_game_id_for_steam_app_id("287700"), "umu-287700");
    }

    #[test]
    fn direct_proton_needs_an_app_id_and_a_steam_compatdata_prefix() {
        let none = BTreeMap::new();
        let root = "/s/steamapps/compatdata/2322010";
        let pfx = "/s/steamapps/compatdata/2322010/pfx";
        assert_eq!(
            direct_proton_steam_app_id(Some("2322010"), root, "", &none),
            Some("2322010")
        );
        assert_eq!(
            direct_proton_steam_app_id(Some("2322010"), pfx, "", &none),
            Some("2322010")
        );
        assert_eq!(direct_proton_steam_app_id(None, root, "", &none), None);
        assert_eq!(
            direct_proton_steam_app_id(Some("2322010"), "/p/game", "", &none),
            None
        );
        assert_eq!(
            direct_proton_steam_app_id(Some("2322010"), "  ", "", &none),
            None
        );
    }

    #[test]
    fn direct_proton_steps_aside_for_an_explicit_umu_gameid() {
        let root = "/s/steamapps/compatdata/2322010";
        let none = BTreeMap::new();
        assert_eq!(
            direct_proton_steam_app_id(Some("2322010"), root, "umu-x", &none),
            None
        );
        let gameid = BTreeMap::from([("GAMEID".to_string(), "umu-x".to_string())]);
        assert_eq!(
            direct_proton_steam_app_id(Some("2322010"), root, "", &gameid),
            None
        );
    }

    #[test]
    fn direct_proton_prefers_a_custom_steam_app_id() {
        let root = "/s/steamapps/compatdata/2322010";
        let custom = BTreeMap::from([("SteamAppId".to_string(), "70".to_string())]);
        assert_eq!(
            direct_proton_steam_app_id(Some("2322010"), root, "", &custom),
            Some("70")
        );
        assert_eq!(
            direct_proton_steam_app_id(None, root, "", &custom),
            Some("70")
        );
        let unusable = BTreeMap::from([("SteamAppId".to_string(), "abc".to_string())]);
        assert_eq!(
            direct_proton_steam_app_id(Some("2322010"), root, "", &unusable),
            None
        );
    }

    #[test]
    fn protonfixes_are_detected_next_to_the_proton_script() {
        let dir = tempfile::tempdir().expect("proton dir");
        let proton = dir.path().join("proton");
        let proton = proton.to_string_lossy();
        assert!(!proton_ships_protonfixes(&proton));
        std::fs::create_dir(dir.path().join("protonfixes")).expect("protonfixes");
        assert!(proton_ships_protonfixes(&proton));
        assert!(!proton_ships_protonfixes(""));
        assert!(!proton_ships_protonfixes("proton"));
    }

    #[test]
    fn merge_exports_all_keys_or_none() {
        let mut map = BTreeMap::new();
        merge_steam_app_id_into_map(&mut map, &request("", "2322010"));
        for key in STEAM_APP_ID_ENV_KEYS {
            assert_eq!(map.get(key).map(String::as_str), Some("2322010"), "{key}");
        }

        let mut empty = BTreeMap::new();
        merge_steam_app_id_into_map(&mut empty, &request("", "0"));
        assert!(empty.is_empty());
    }
}
