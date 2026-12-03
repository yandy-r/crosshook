use std::path::Path;

use super::types::{EnvVarSource, PreviewEnvVar};
use crate::launch::optimizations::LaunchDirectives;
use crate::launch::request::LaunchRequest;
use crate::launch::runtime_helpers::{
    collect_pressure_vessel_paths, env_value, launch_steam_app_id,
    resolve_host_dbus_session_bus_address, resolve_host_x11_display, resolve_proton_paths,
    resolve_steam_client_install_path, DEFAULT_HOST_PATH, STEAM_APP_ID_ENV_KEYS,
};
use crate::launch::script_runner::{
    proton_path_dirname, resolve_launch_proton_path, resolved_umu_game_id_for_env,
    resolved_umu_store_for_env, should_use_umu,
};
use crate::platform::normalize_flatpak_host_path;

/// Collects host environment variables that will be passed through to the launch command.
///
/// `DISPLAY`/`XAUTHORITY` follow the launch builders' resolution
/// ([`resolve_host_x11_display`]): the host session's values, and no entry at
/// all when none is known (never an empty `DISPLAY`).
pub(super) fn collect_host_environment(env: &mut Vec<PreviewEnvVar>) {
    const DEFAULT_SHELL: &str = "/bin/bash";
    let host_vars: &[(&str, &str)] = &[
        ("HOME", ""),
        ("USER", ""),
        ("LOGNAME", ""),
        ("SHELL", DEFAULT_SHELL),
        ("PATH", DEFAULT_HOST_PATH),
    ];
    let session_vars: &[(&str, &str)] = &[("WAYLAND_DISPLAY", ""), ("XDG_RUNTIME_DIR", "")];
    let host = |key: &str, value: String| PreviewEnvVar {
        key: key.to_string(),
        value,
        source: EnvVarSource::Host,
    };

    for (key, default) in host_vars {
        env.push(host(key, env_value(key, default)));
    }
    if let Some(host_display) = resolve_host_x11_display() {
        env.push(host("DISPLAY", host_display.display));
        if let Some(xauthority) = host_display.xauthority {
            env.push(host("XAUTHORITY", xauthority));
        }
    }
    for (key, default) in session_vars {
        env.push(host(key, env_value(key, default)));
    }
    // Under Flatpak the builders pass the host bus, not the sandbox's.
    env.push(host(
        "DBUS_SESSION_BUS_ADDRESS",
        resolve_host_dbus_session_bus_address(),
    ));
}

/// Collects Proton runtime environment variables for `proton_run` launches.
///
/// Uses `resolve_wine_prefix_path()` heuristic for WINEPREFIX resolution,
/// which differs from `steam_applaunch` (hardcoded `{compatdata}/pfx`). On the
/// umu-run path WINEPREFIX is the compat-data directory, as the builders pass it.
/// `force_no_umu` mirrors the builders' umu opt-out for this request.
pub(super) fn collect_runtime_proton_environment(
    request: &LaunchRequest,
    force_no_umu: bool,
    env: &mut Vec<PreviewEnvVar>,
) {
    // The builders resolve the prefix from its host path (Flatpak
    // `/run/host/…` mounts mapped back).
    let prefix_path = normalize_flatpak_host_path(&request.runtime.prefix_path);
    let resolved_paths = resolve_proton_paths(Path::new(prefix_path.trim()));
    let (use_umu, _umu_run_path) = should_use_umu(request, force_no_umu);
    let compat_data_path = resolved_paths
        .compat_data_path
        .to_string_lossy()
        .into_owned();
    let wine_prefix = if use_umu && !compat_data_path.trim().is_empty() {
        compat_data_path.clone()
    } else {
        resolved_paths
            .wine_prefix_path
            .to_string_lossy()
            .into_owned()
    };

    env.push(PreviewEnvVar {
        key: "WINEPREFIX".to_string(),
        value: wine_prefix,
        source: EnvVarSource::ProtonRuntime,
    });

    env.push(PreviewEnvVar {
        key: "STEAM_COMPAT_DATA_PATH".to_string(),
        value: compat_data_path,
        source: EnvVarSource::ProtonRuntime,
    });

    if let Some(app_id) = launch_steam_app_id(request) {
        for key in STEAM_APP_ID_ENV_KEYS {
            env.push(PreviewEnvVar {
                key: key.to_string(),
                value: app_id.to_string(),
                source: EnvVarSource::ProtonRuntime,
            });
        }
    }

    if let Some(steam_client_path) =
        resolve_steam_client_install_path(request.steam.steam_client_install_path.trim())
    {
        env.push(PreviewEnvVar {
            key: "STEAM_COMPAT_CLIENT_INSTALL_PATH".to_string(),
            value: steam_client_path,
            source: EnvVarSource::ProtonRuntime,
        });
    }

    // umu-run gets the GAMEID (and STORE) the builders resolve.
    if use_umu {
        env.push(PreviewEnvVar {
            key: "GAMEID".to_string(),
            value: resolved_umu_game_id_for_env(request),
            source: EnvVarSource::ProtonRuntime,
        });
        if let Some(store) = resolved_umu_store_for_env(request) {
            env.push(PreviewEnvVar {
                key: "STORE".to_string(),
                value: store,
                source: EnvVarSource::ProtonRuntime,
            });
        }
    }

    // The game and trainer builders pass PROTON_VERB to umu-run only; direct
    // Proton takes the verb as an argument (`ProtonInvocation::Direct`).
    let proton_verb = match (use_umu, request.launch_trainer_only) {
        (false, _) => None,
        (true, false) => Some("waitforexitandrun"),
        (true, true) => Some("runinprefix"),
    };
    if let Some(proton_verb) = proton_verb {
        env.push(PreviewEnvVar {
            key: "PROTON_VERB".to_string(),
            value: proton_verb.to_string(),
            source: EnvVarSource::ProtonRuntime,
        });
    }

    let pressure_vessel_paths = collect_pressure_vessel_paths(request).join(":");
    env.push(PreviewEnvVar {
        key: "STEAM_COMPAT_LIBRARY_PATHS".to_string(),
        value: pressure_vessel_paths.clone(),
        source: EnvVarSource::ProtonRuntime,
    });
    env.push(PreviewEnvVar {
        key: "PRESSURE_VESSEL_FILESYSTEMS_RW".to_string(),
        value: pressure_vessel_paths,
        source: EnvVarSource::ProtonRuntime,
    });

    if use_umu {
        let resolved = resolve_launch_proton_path(
            request.runtime.proton_path.trim(),
            request.steam.steam_client_install_path.trim(),
        );
        let dirname = proton_path_dirname(resolved.trim());
        env.push(PreviewEnvVar {
            key: "PROTONPATH".to_string(),
            value: dirname,
            source: EnvVarSource::ProtonRuntime,
        });
    }
}

/// Collects Steam-specific Proton environment variables for `steam_applaunch` launches.
///
/// Uses hardcoded `{compatdata}/pfx` for WINEPREFIX, NOT `resolve_wine_prefix_path()`.
pub(super) fn collect_steam_proton_environment(
    request: &LaunchRequest,
    env: &mut Vec<PreviewEnvVar>,
) {
    let compatdata = request.steam.compatdata_path.trim();

    env.push(PreviewEnvVar {
        key: "STEAM_COMPAT_DATA_PATH".to_string(),
        value: compatdata.to_string(),
        source: EnvVarSource::SteamProton,
    });

    env.push(PreviewEnvVar {
        key: "STEAM_COMPAT_CLIENT_INSTALL_PATH".to_string(),
        value: request.steam.steam_client_install_path.trim().to_string(),
        source: EnvVarSource::SteamProton,
    });

    env.push(PreviewEnvVar {
        key: "WINEPREFIX".to_string(),
        value: Path::new(compatdata)
            .join("pfx")
            .to_string_lossy()
            .into_owned(),
        source: EnvVarSource::SteamProton,
    });
}

pub(super) fn merge_optimization_and_custom_preview_env(
    request: &LaunchRequest,
    directives: &LaunchDirectives,
    env: &mut Vec<PreviewEnvVar>,
) {
    for (key, value) in &directives.env {
        upsert_preview_env(env, key, value, EnvVarSource::LaunchOptimization);
    }
    for (key, value) in &request.custom_env_vars {
        upsert_preview_env(env, key, value, EnvVarSource::ProfileCustom);
    }
}

pub(super) fn merge_custom_preview_env_only(request: &LaunchRequest, env: &mut Vec<PreviewEnvVar>) {
    for (key, value) in &request.custom_env_vars {
        upsert_preview_env(env, key, value, EnvVarSource::ProfileCustom);
    }
}

pub(super) fn upsert_preview_env(
    env: &mut Vec<PreviewEnvVar>,
    key: &str,
    value: &str,
    source: EnvVarSource,
) {
    if let Some(existing) = env.iter_mut().find(|e| e.key == key) {
        existing.value = value.to_string();
        existing.source = source;
    } else {
        env.push(PreviewEnvVar {
            key: key.to_string(),
            value: value.to_string(),
            source,
        });
    }
}

/// Inserts a preview env var only if the key is not already present.
pub(super) fn insert_preview_env_if_absent(
    env: &mut Vec<PreviewEnvVar>,
    key: &str,
    value: &str,
    source: EnvVarSource,
) {
    if !env.iter().any(|e| e.key == key) {
        env.push(PreviewEnvVar {
            key: key.to_string(),
            value: value.to_string(),
            source,
        });
    }
}

/// Injects `MANGOHUD_CONFIGFILE` (and optionally `MANGOHUD_CONFIG=read_cfg`) into the preview
/// environment vars when the profile has MangoHud config enabled.
///
/// Respects user-supplied `MANGOHUD_CONFIGFILE` in `custom_env_vars` by skipping injection when
/// the key is already present.  The preview path does not check whether the config file exists on
/// disk — it shows what *would* be set.
pub(super) fn inject_mangohud_config_preview_env(
    env: &mut Vec<PreviewEnvVar>,
    request: &LaunchRequest,
    gamescope_active: bool,
    wrappers_had_mangohud: bool,
) {
    fn ensure_mangohud_read_cfg(
        env: &mut Vec<PreviewEnvVar>,
        gamescope_active: bool,
        wrappers_had_mangohud: bool,
    ) {
        if gamescope_active && wrappers_had_mangohud {
            insert_preview_env_if_absent(
                env,
                "MANGOHUD_CONFIG",
                "read_cfg",
                EnvVarSource::ProfileCustom,
            );
        }
    }

    if !request.mangohud.enabled {
        return;
    }

    let user_overrode_configfile = request.custom_env_vars.contains_key("MANGOHUD_CONFIGFILE");

    // Inject MANGOHUD_CONFIGFILE only when the user hasn't explicitly set it.
    if !user_overrode_configfile {
        let profile_name = match request.profile_name.as_deref().filter(|n| !n.is_empty()) {
            Some(n) => n,
            None => {
                // Still fall through to set read_cfg below if gamescope is active.
                ensure_mangohud_read_cfg(env, gamescope_active, wrappers_had_mangohud);
                return;
            }
        };

        let base_path = match crate::platform::base_dirs() {
            Some(dirs) => dirs.config_dir().join("crosshook").join("profiles"),
            None => {
                ensure_mangohud_read_cfg(env, gamescope_active, wrappers_had_mangohud);
                return;
            }
        };

        let conf_path = crate::profile::mangohud::mangohud_conf_path(&base_path, profile_name);
        let conf_path_str = conf_path.to_string_lossy().into_owned();

        insert_preview_env_if_absent(
            env,
            "MANGOHUD_CONFIGFILE",
            &conf_path_str,
            EnvVarSource::ProfileCustom,
        );
    }

    // Always set read_cfg for gamescope compatibility, regardless of who supplied MANGOHUD_CONFIGFILE.
    ensure_mangohud_read_cfg(env, gamescope_active, wrappers_had_mangohud);
}
