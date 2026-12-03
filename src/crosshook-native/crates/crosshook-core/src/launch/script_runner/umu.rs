use std::collections::BTreeMap;

use super::proton_resolution::resolve_launch_proton_path;
use crate::launch::request::UmuGameIdResolutionSource;
use crate::launch::runtime_helpers::{
    custom_steam_app_id, direct_proton_steam_app_id, is_usable_steam_app_id, launch_steam_app_id,
    proton_ships_protonfixes, resolve_umu_run_path, umu_game_id_for_steam_app_id,
};
use crate::launch::{LaunchRequest, METHOD_STEAM_APPLAUNCH};

/// Returns the best available identifier for umu-run's `GAMEID`.
///
/// Precedence: `runtime.umu_game_id` (user protonfix override) → `steam.app_id` →
/// `runtime.steam_app_id` → `""`.
pub(crate) fn resolve_steam_app_id_for_umu(request: &LaunchRequest) -> &str {
    let umu_override = request.runtime.umu_game_id.trim();
    if !umu_override.is_empty() {
        return umu_override;
    }
    let steam_id = request.steam.app_id.trim();
    if !steam_id.is_empty() {
        return steam_id;
    }
    let runtime_id = request.runtime.steam_app_id.trim();
    if !runtime_id.is_empty() {
        return runtime_id;
    }
    ""
}

/// The `GAMEID` umu-run gets.
///
/// Precedence: a custom `SteamAppId` (unless `runtime.umu_game_id` is set) →
/// the launch-time resolution → `runtime.umu_game_id` (passed as-is) → the
/// launch's Steam app ID → `umu-0`. A Steam app ID becomes `umu-<id>`:
/// umu-run (1.4.4 `set_env`) overwrites `SteamAppId`/`SteamGameId` from
/// GAMEID and exports `0` for a bare number (YAN-2828), so a custom
/// `SteamAppId` only reaches the game through GAMEID. See
/// [`crate::launch::runtime_helpers::steam_app_identity`] for the protonfixes
/// trade-off.
pub(crate) fn resolved_umu_game_id_for_env(request: &LaunchRequest) -> String {
    if let Some(custom) = custom_app_id_for_gameid(request) {
        return umu_game_id_for_steam_app_id(custom);
    }
    if let Some(resolution) = &request.resolved_umu_game_id {
        let trimmed = resolution.game_id.trim();
        if !trimmed.is_empty() {
            if resolution.source == UmuGameIdResolutionSource::SteamAppId
                && is_usable_steam_app_id(trimmed)
            {
                return umu_game_id_for_steam_app_id(trimmed);
            }
            return trimmed.to_string();
        }
    }
    let explicit = request.runtime.umu_game_id.trim();
    if !explicit.is_empty() {
        return explicit.to_string();
    }
    launch_steam_app_id(request)
        .map(umu_game_id_for_steam_app_id)
        .unwrap_or_else(|| "umu-0".to_string())
}

/// A custom `SteamAppId` that decides the GAMEID: only when the profile sets
/// no explicit umu GAMEID override.
fn custom_app_id_for_gameid(request: &LaunchRequest) -> Option<&str> {
    if !request.runtime.umu_game_id.trim().is_empty() {
        return None;
    }
    custom_steam_app_id(&request.custom_env_vars)
}

/// The `STORE` umu-run gets, if any. A GAMEID derived from a Steam app ID gets
/// none: with `STORE=steam`, umu-protonfixes would look for
/// `gamefixes-steam.umu-<id>`, which never exists, instead of
/// `gamefixes-umu.umu-<id>`.
pub(crate) fn resolved_umu_store_for_env(request: &LaunchRequest) -> Option<String> {
    if custom_app_id_for_gameid(request).is_some() {
        return None;
    }
    request
        .resolved_umu_game_id
        .as_ref()
        .filter(|resolution| resolution.source != UmuGameIdResolutionSource::SteamAppId)
        .and_then(|resolution| resolution.store.as_deref())
        .map(str::trim)
        .filter(|store| !store.is_empty())
        .map(str::to_string)
}

/// Points umu-run's `WINEPREFIX` at the compat-data directory.
///
/// umu-run treats `WINEPREFIX` as the compat-data directory: it runs
/// `setup_pfx` there and sets `STEAM_COMPAT_DATA_PATH` to it. Given a Steam
/// compatdata `…/<appid>/pfx` it wrote a `pfx -> .` link and its compat files
/// into the real Wine prefix (YAN-2829). Given the root, it finds Steam's
/// `pfx` directory and leaves it alone. A prefix without a `pfx` directory has
/// the same value in both keys, so it is unchanged. `custom_env_vars` are
/// applied later and still win.
pub(super) fn point_umu_wineprefix_at_compat_data(env: &mut BTreeMap<String, String>) {
    let Some(compat_data) = env
        .get("STEAM_COMPAT_DATA_PATH")
        .filter(|path| !path.trim().is_empty())
        .cloned()
    else {
        return;
    };
    env.insert("WINEPREFIX".to_string(), compat_data);
}

/// Whether umu is off for this request: a Steam trainer runs through the
/// direct Proton builder without umu on every build (YAN-2842).
pub(crate) fn force_no_umu_for_launch_request(request: &LaunchRequest) -> bool {
    request.launch_trainer_only && request.resolved_method() == METHOD_STEAM_APPLAUNCH
}

/// The Steam app ID that keeps umu preference `auto` on direct Proton, if any:
/// a Steam game in a Steam compatdata prefix, on a Proton that ships
/// protonfixes, keeps both its app ID and its `gamefixes-steam` protonfix only
/// there (YAN-2841; see [`crate::launch::runtime_helpers::steam_app_identity`]).
pub(crate) fn auto_direct_proton_steam_app_id(request: &LaunchRequest) -> Option<&str> {
    direct_proton_steam_app_id(
        launch_steam_app_id(request),
        &request.runtime.prefix_path,
        &request.runtime.umu_game_id,
        &request.custom_env_vars,
    )
    .filter(|_| {
        proton_ships_protonfixes(&resolve_launch_proton_path(
            request.runtime.proton_path.trim(),
            request.steam.steam_client_install_path.trim(),
        ))
    })
}

pub(crate) fn should_use_umu(
    request: &LaunchRequest,
    force_no_umu: bool,
) -> (bool, Option<String>) {
    use crate::settings::UmuPreference;
    if force_no_umu {
        tracing::info!(
            preference = ?request.umu_preference,
            "should_use_umu: force_no_umu=true → direct Proton"
        );
        return (false, None);
    }
    match request.umu_preference {
        UmuPreference::Proton => {
            tracing::info!(
                preference = ?request.umu_preference,
                "should_use_umu: preference = Proton → direct Proton"
            );
            return (false, None);
        }
        UmuPreference::Auto => {
            if let Some(app_id) = auto_direct_proton_steam_app_id(request) {
                tracing::info!(
                    preference = ?request.umu_preference,
                    steam_app_id = app_id,
                    "should_use_umu: Steam game in a Steam compatdata prefix → direct Proton (keeps its Steam protonfix)"
                );
                return (false, None);
            }
        }
        UmuPreference::Umu => {}
    }
    match resolve_umu_run_path() {
        Some(path) => {
            tracing::info!(
                preference = ?request.umu_preference,
                umu_run_path = %path,
                "should_use_umu: using umu-run"
            );
            (true, Some(path))
        }
        None => {
            tracing::info!(
                preference = ?request.umu_preference,
                path_env = ?std::env::var_os("PATH"),
                "should_use_umu: umu-run not found on PATH → direct Proton"
            );
            (false, None)
        }
    }
}

pub(crate) fn proton_path_dirname(proton_path: &str) -> String {
    std::path::Path::new(proton_path.trim())
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub(super) fn warn_on_umu_fallback(request: &LaunchRequest) {
    use crate::settings::UmuPreference;
    if request.umu_preference == UmuPreference::Umu {
        tracing::warn!(
            "umu preference requested but umu-run is not on PATH; falling back to direct Proton for this launch"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{
        point_umu_wineprefix_at_compat_data, resolved_umu_game_id_for_env,
        resolved_umu_store_for_env,
    };
    use crate::launch::request::{
        UmuGameIdLookupKey, UmuGameIdResolution, UmuGameIdResolutionSource,
    };
    use crate::launch::LaunchRequest;

    #[test]
    fn resolved_umu_game_id_prefers_runtime_umu_game_id_over_steam_app_id() {
        let mut request = LaunchRequest::default();
        request.steam.app_id = "70".to_string();
        request.runtime.umu_game_id = "custom-7".to_string();
        assert_eq!(resolved_umu_game_id_for_env(&request), "custom-7");
    }

    #[test]
    fn resolved_umu_game_id_falls_back_to_umu_0_when_all_ids_empty() {
        let request = LaunchRequest::default();
        assert_eq!(resolved_umu_game_id_for_env(&request), "umu-0");
    }

    #[test]
    fn resolved_umu_game_id_maps_runtime_steam_app_id_when_steam_app_id_empty() {
        let mut request = LaunchRequest::default();
        request.runtime.steam_app_id = "999".to_string();
        assert_eq!(resolved_umu_game_id_for_env(&request), "umu-999");
    }

    #[test]
    fn resolved_umu_game_id_ignores_an_unusable_steam_app_id() {
        let mut request = LaunchRequest::default();
        request.steam.app_id = "0".to_string();
        assert_eq!(resolved_umu_game_id_for_env(&request), "umu-0");
    }

    #[test]
    fn point_umu_wineprefix_uses_compat_data_path_only_when_set() {
        let mut env = std::collections::BTreeMap::from([
            ("WINEPREFIX".to_string(), "/c/287700/pfx".to_string()),
            (
                "STEAM_COMPAT_DATA_PATH".to_string(),
                "/c/287700".to_string(),
            ),
        ]);
        point_umu_wineprefix_at_compat_data(&mut env);
        assert_eq!(env["WINEPREFIX"], "/c/287700");

        let mut no_compat =
            std::collections::BTreeMap::from([("WINEPREFIX".to_string(), "/p".to_string())]);
        point_umu_wineprefix_at_compat_data(&mut no_compat);
        assert_eq!(no_compat["WINEPREFIX"], "/p");
    }

    #[test]
    fn resolved_umu_game_id_prefers_resolved_lookup_result() {
        let mut request = LaunchRequest::default();
        request.steam.app_id = "70".to_string();
        request.runtime.umu_game_id = "custom-7".to_string();
        request.resolved_umu_game_id = Some(UmuGameIdResolution {
            game_id: "UMU-RESOLVED".to_string(),
            store: Some("gog".to_string()),
            source: UmuGameIdResolutionSource::FreshLookup,
            lookup_key: Some(UmuGameIdLookupKey {
                store: "gog".to_string(),
                codename: "game".to_string(),
            }),
            fetched_at: None,
            expires_at: None,
            error_category: None,
        });

        assert_eq!(resolved_umu_game_id_for_env(&request), "UMU-RESOLVED");
        assert_eq!(resolved_umu_store_for_env(&request).as_deref(), Some("gog"));
    }

    #[test]
    fn resolved_umu_store_ignores_empty_store() {
        let mut request = LaunchRequest::default();
        request.resolved_umu_game_id = Some(UmuGameIdResolution {
            game_id: "UMU-RESOLVED".to_string(),
            store: Some("   ".to_string()),
            source: UmuGameIdResolutionSource::FreshLookup,
            lookup_key: None,
            fetched_at: None,
            expires_at: None,
            error_category: None,
        });

        assert_eq!(resolved_umu_store_for_env(&request), None);
    }
}
