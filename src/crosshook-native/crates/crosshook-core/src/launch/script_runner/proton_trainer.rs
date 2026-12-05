use std::path::Path;

use tokio::process::Command;

use super::common::{gamescope_pid_capture_for, prepare_gamescope_launch, should_skip_gamescope};
use super::proton_resolution::resolve_launch_proton_path;
use super::trainer_staging::stage_trainer_into_prefix_with;
use super::umu::{
    point_umu_wineprefix_at_compat_data, proton_path_dirname, resolved_umu_game_id_for_env,
    resolved_umu_store_for_env, should_use_umu, warn_on_umu_fallback,
};
use crate::launch::runtime_helpers::{
    build_direct_proton_command_with_wrappers_in_directory,
    build_proton_command_with_gamescope_pid_capture_in_directory_inner,
    collect_pressure_vessel_paths, is_unshare_net_available, launch_environment_map,
    merge_runtime_proton_into_map, merge_steam_app_id_into_map,
    resolve_effective_working_directory, ProtonInvocation,
};
use crate::launch::{LaunchRequest, METHOD_PROTON_RUN, WINE_ENV_VARS_TO_CLEAR};
use crate::platform::GatewayHostPathProbe;
use crate::platform::{self, normalize_flatpak_host_path};
use crate::profile::TrainerLoadingMode;

/// The `proton_run` request a Steam trainer runs as, natively and inside
/// Flatpak: the Steam compatdata becomes the prefix and the Steam Proton the
/// runtime Proton.
///
/// The launch service builds the trainer's hook environment from the same
/// request, so hooks see what the trainer process sees.
pub fn steam_trainer_request(request: &LaunchRequest) -> LaunchRequest {
    let mut direct_request = request.clone();
    direct_request.method = METHOD_PROTON_RUN.to_string();
    direct_request.runtime.prefix_path =
        normalize_flatpak_host_path(&request.steam.compatdata_path);
    direct_request.runtime.proton_path = request.steam.proton_path.clone();
    direct_request
}

/// Builds a Steam trainer launch through the direct Proton builder, as
/// [`steam_trainer_request`]. UMU is always off for this path.
///
/// Inside Flatpak, a gamescope-wrapped trainer writes its host gamescope PID
/// to `<log_path>.gamescope.pid`, the file the session watchdog waits for.
pub fn build_steam_trainer_command(
    request: &LaunchRequest,
    log_path: &Path,
) -> std::io::Result<Command> {
    build_proton_trainer_command_inner(
        &steam_trainer_request(request),
        log_path,
        /*force_no_umu=*/ true,
        platform::is_flatpak(),
    )
}

/// Builds a `proton_run` trainer launch.
///
/// Inside Flatpak, a gamescope-wrapped trainer writes its host gamescope PID
/// to `<log_path>.gamescope.pid`, the file the session watchdog waits for.
pub fn build_proton_trainer_command(
    request: &LaunchRequest,
    log_path: &Path,
) -> std::io::Result<Command> {
    build_proton_trainer_command_inner(
        request,
        log_path,
        /*force_no_umu=*/ false,
        platform::is_flatpak(),
    )
}

/// Shared trainer builder. `flatpak` decides whether a gamescope-wrapped
/// trainer runs through the PID-capture shell, so tests can cover both shapes
/// without a sandbox; the non-gamescope branch still detects the real sandbox.
pub(crate) fn build_proton_trainer_command_inner(
    request: &LaunchRequest,
    log_path: &Path,
    force_no_umu: bool,
    flatpak: bool,
) -> std::io::Result<Command> {
    let normalized_prefix_path = normalize_flatpak_host_path(&request.runtime.prefix_path);
    let normalized_trainer_host_path = normalize_flatpak_host_path(&request.trainer_host_path);
    let normalized_working_directory =
        normalize_flatpak_host_path(&request.runtime.working_directory);
    let effective_working_directory = resolve_effective_working_directory(
        normalized_working_directory.trim(),
        Path::new(normalized_trainer_host_path.trim()),
    );
    let trainer_launch_path = match request.trainer_loading_mode {
        TrainerLoadingMode::SourceDirectory => normalized_trainer_host_path.trim().to_string(),
        TrainerLoadingMode::CopyToPrefix => stage_trainer_into_prefix_with(
            Path::new(normalized_prefix_path.trim()),
            Path::new(normalized_trainer_host_path.trim()),
            &GatewayHostPathProbe,
            flatpak,
        )?,
    };

    let effective_wrappers = if request.network_isolation && is_unshare_net_available() {
        vec!["unshare".to_string(), "--net".to_string()]
    } else {
        Vec::new()
    };

    let trainer_gamescope = request.resolved_trainer_gamescope();
    let gamescope_active = trainer_gamescope.enabled && !should_skip_gamescope(&trainer_gamescope);

    let (use_umu, umu_run_path) = should_use_umu(request, force_no_umu);
    if !use_umu && !force_no_umu {
        warn_on_umu_fallback(request);
    }

    let resolved_proton_path = resolve_launch_proton_path(
        request.runtime.proton_path.trim(),
        request.steam.steam_client_install_path.trim(),
    );

    let mut env = launch_environment_map(flatpak, &request.custom_env_vars);
    merge_runtime_proton_into_map(
        &mut env,
        request.runtime.prefix_path.trim(),
        request.steam.steam_client_install_path.trim(),
    );
    merge_steam_app_id_into_map(&mut env, request);
    if use_umu {
        point_umu_wineprefix_at_compat_data(&mut env);
        env.insert("GAMEID".to_string(), resolved_umu_game_id_for_env(request));
        if let Some(store) = resolved_umu_store_for_env(request) {
            env.insert("STORE".to_string(), store);
        }
        env.insert("PROTON_VERB".to_string(), "runinprefix".to_string());
        env.insert(
            "PROTONPATH".to_string(),
            proton_path_dirname(resolved_proton_path.trim()),
        );
    }
    let pressure_vessel_paths = collect_pressure_vessel_paths(request).join(":");
    env.insert(
        "STEAM_COMPAT_LIBRARY_PATHS".to_string(),
        pressure_vessel_paths.clone(),
    );
    env.insert(
        "PRESSURE_VESSEL_FILESYSTEMS_RW".to_string(),
        pressure_vessel_paths,
    );
    let program_path = if use_umu {
        umu_run_path
            .as_deref()
            .expect("use_umu implies umu_run_path")
            .to_string()
    } else {
        resolved_proton_path.clone()
    };
    let resolved_steam_client_install_path = env
        .get("STEAM_COMPAT_CLIENT_INSTALL_PATH")
        .map(String::as_str)
        .unwrap_or("");
    tracing::debug!(
        configured_proton_path = request.runtime.proton_path.trim(),
        resolved_proton_path = resolved_proton_path.trim(),
        steam_client_install_path = resolved_steam_client_install_path,
        target_path = trainer_launch_path.as_str(),
        trainer_host_path = normalized_trainer_host_path.trim(),
        working_directory = effective_working_directory.as_deref().unwrap_or(""),
        gamescope_active,
        wrapper_count = effective_wrappers.len(),
        trainer_loading_mode = request.trainer_loading_mode.as_str(),
        use_umu,
        umu_run_path = umu_run_path.as_deref().unwrap_or(""),
        "building proton trainer launch"
    );

    let mut command = if gamescope_active {
        let (gamescope_args, filtered_wrappers) =
            prepare_gamescope_launch(&trainer_gamescope, &effective_wrappers);
        let pid_capture_path = gamescope_pid_capture_for(log_path, flatpak);
        build_proton_command_with_gamescope_pid_capture_in_directory_inner(
            program_path.as_str(),
            &filtered_wrappers,
            &gamescope_args,
            &env,
            effective_working_directory.as_deref(),
            &request.custom_env_vars,
            pid_capture_path.as_deref(),
            flatpak,
            ProtonInvocation::for_target(use_umu, true),
        )
    } else {
        build_direct_proton_command_with_wrappers_in_directory(
            program_path.as_str(),
            &effective_wrappers,
            &env,
            effective_working_directory.as_deref(),
            &request.custom_env_vars,
            ProtonInvocation::for_target(use_umu, true),
        )
    };
    command.arg(trainer_launch_path);
    if !flatpak {
        clear_inherited_wine_env(&mut command);
    }
    Ok(command)
}

/// Removes every [`WINE_ENV_VARS_TO_CLEAR`] variable the command does not set
/// itself, so a native trainer (Steam or `proton_run`) never inherits
/// CrossHook's own Wine/Proton session (`WINESERVER`, `LD_PRELOAD`, …), as
/// the old Steam host runner's `unset` list guaranteed.
///
/// Values the builder or the profile's custom map set are kept. Only called
/// outside Flatpak: there the host process already starts from
/// `flatpak-spawn --clear-env`, and the env travels as `--env=` arguments.
fn clear_inherited_wine_env(command: &mut Command) {
    let set: Vec<String> = command
        .as_std()
        .get_envs()
        .filter(|(_, value)| value.is_some())
        .map(|(key, _)| key.to_string_lossy().into_owned())
        .collect();
    for key in WINE_ENV_VARS_TO_CLEAR {
        if !set.iter().any(|set_key| set_key == key) {
            command.env_remove(key);
        }
    }
}
