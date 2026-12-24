use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use tokio::process::Command;

use super::common::{
    collect_trainer_builtin_env_keys, insert_sorted_env_key_list,
    merge_mangohud_config_env_into_map, should_skip_gamescope, validation_error_to_io_error,
};
use super::proton_resolution::resolve_launch_proton_path;
use crate::launch::runtime_helpers::{
    build_gamescope_args, is_unshare_net_available, launch_environment_map,
    merge_optimization_and_custom_into_map, merge_steam_compat_env, DEFAULT_HOST_PATH,
};
use crate::launch::{resolve_launch_directives_for_method, LaunchRequest, METHOD_PROTON_RUN};
use crate::platform::{self, host_command_with_env_inner, normalize_flatpak_host_path};
use crate::profile::GamescopeConfig;
use crate::runtime_files::stage_host_scripts;

const BASH_EXECUTABLE: &str = "/bin/bash";
const DEFAULT_GAME_STARTUP_DELAY_SECONDS: &str = "30";
const DEFAULT_GAME_TIMEOUT_SECONDS: &str = "90";
const DEFAULT_TRAINER_TIMEOUT_SECONDS: &str = "10";

/// Root of the Flatpak deployment, which exists only inside the sandbox.
const FLATPAK_APP_ROOT: &str = "/app";

/// Copies the helper at `script_path`, with the helpers it runs and sources,
/// to a private directory the host can see and returns the copy's path.
fn stage_helper_for_host(script_path: &Path) -> std::io::Result<PathBuf> {
    let (Some(source_dir), Some(name)) = (script_path.parent(), script_path.file_name()) else {
        return Err(std::io::Error::other("invalid Steam helper path"));
    };
    let staged_dir = stage_host_scripts(source_dir).map_err(|error| {
        tracing::error!(%error, "failed to stage the Steam helpers for the host");
        std::io::Error::other(
            "could not copy the Steam helpers to a private directory the host can see, \
             which network isolation needs under Flatpak",
        )
    })?;
    Ok(staged_dir.join(name))
}

/// `search_path` without the directories below `/app`, or the default host
/// `PATH` when nothing else is left.
fn host_search_path(search_path: &str) -> String {
    let kept: Vec<&str> = search_path
        .split(':')
        .filter(|directory| !Path::new(directory).starts_with(FLATPAK_APP_ROOT))
        .collect();
    if kept.is_empty() {
        DEFAULT_HOST_PATH.to_string()
    } else {
        kept.join(":")
    }
}

/// Builds the host-side `unshare --net` command. `script_path` must be visible
/// to the host.
fn build_flatpak_unshare_bash_command(
    script_path: &Path,
    env: &BTreeMap<String, String>,
    custom_env: &BTreeMap<String, String>,
) -> Command {
    let mut base = env.clone();
    for key in custom_env.keys() {
        base.remove(key);
    }
    for key in [
        "HOME",
        "USER",
        "LOGNAME",
        "SHELL",
        "PATH",
        // No DISPLAY/XAUTHORITY: the sandbox values are never the host's,
        // and `host_environment_map` already carries the host ones when known.
        "WAYLAND_DISPLAY",
        "GAMESCOPE_WAYLAND_DISPLAY",
        "XDG_RUNTIME_DIR",
        "DBUS_SESSION_BUS_ADDRESS",
        "XDG_SESSION_TYPE",
        "XDG_CURRENT_DESKTOP",
    ] {
        if let Ok(value) = std::env::var(key) {
            if !value.trim().is_empty() {
                base.entry(key.to_string()).or_insert(value);
            }
        }
    }
    if let Some(search_path) = base.get_mut("PATH") {
        *search_path = host_search_path(search_path);
    }
    let mut cmd = host_command_with_env_inner("unshare", &base, custom_env, true);
    cmd.args(["--net", BASH_EXECUTABLE]);
    cmd.arg(script_path);
    cmd
}

/// Builds the Steam helper launch for the helper script at `script_path`.
///
/// Under Flatpak a network-isolated launch runs the helper on the host, from a
/// host-visible copy: the bundled one in `/app/resources` exists only inside
/// the sandbox.
pub fn build_helper_command(
    request: &LaunchRequest,
    script_path: &Path,
    log_path: &Path,
) -> std::io::Result<Command> {
    let isolate_network =
        request.network_isolation && !request.launch_game_only && is_unshare_net_available();
    build_helper_command_with(
        request,
        script_path,
        log_path,
        platform::is_flatpak(),
        isolate_network,
        stage_helper_for_host,
    )
}

/// [`build_helper_command`] with the platform facts and the staging of the
/// helper for the host passed in.
pub(super) fn build_helper_command_with(
    request: &LaunchRequest,
    script_path: &Path,
    log_path: &Path,
    flatpak: bool,
    isolate_network: bool,
    stage_for_host: impl FnOnce(&Path) -> std::io::Result<PathBuf>,
) -> std::io::Result<Command> {
    let directives = resolve_launch_directives_for_method(
        &request.optimizations.enabled_option_ids,
        METHOD_PROTON_RUN,
    )
    .map_err(validation_error_to_io_error)?;
    let mut env = launch_environment_map(flatpak, &request.custom_env_vars);
    merge_steam_compat_env(&mut env, request);
    merge_optimization_and_custom_into_map(&mut env, &directives.env, &BTreeMap::new());
    let trainer_gamescope = request.resolved_trainer_gamescope();
    let trainer_wrappers_had_mangohud = directives.wrappers.iter().any(|w| w.trim() == "mangohud");
    merge_mangohud_config_env_into_map(
        &mut env,
        request,
        steam_helper_mangohud_read_cfg_gamescope(request),
        trainer_wrappers_had_mangohud,
    );
    let builtin_trainer_env_keys = collect_trainer_builtin_env_keys(&env, &request.custom_env_vars);
    insert_sorted_env_key_list(
        &mut env,
        "CROSSHOOK_TRAINER_BUILTIN_ENV_KEYS",
        builtin_trainer_env_keys,
    );
    insert_sorted_env_key_list(
        &mut env,
        "CROSSHOOK_TRAINER_CUSTOM_ENV_KEYS",
        request.custom_env_vars.keys().cloned(),
    );
    let mut base_for_flatpak = env.clone();
    for key in request.custom_env_vars.keys() {
        base_for_flatpak.remove(key);
    }
    let resolved_proton_path = resolve_launch_proton_path(
        request.steam.proton_path.as_str(),
        request.steam.steam_client_install_path.as_str(),
    );
    let normalized_steam_client_install_path =
        normalize_flatpak_host_path(&request.steam.steam_client_install_path);

    tracing::debug!(
        configured_proton_path = request.steam.proton_path.trim(),
        resolved_proton_path = resolved_proton_path.trim(),
        steam_client_install_path = normalized_steam_client_install_path.trim(),
        helper_script = %script_path.display(),
        launch_game_only = request.launch_game_only,
        launch_trainer_only = request.launch_trainer_only,
        "building steam helper launch"
    );

    let mut command = if isolate_network {
        if flatpak {
            build_flatpak_unshare_bash_command(
                &stage_for_host(script_path)?,
                &base_for_flatpak,
                &request.custom_env_vars,
            )
        } else {
            merge_optimization_and_custom_into_map(
                &mut env,
                &directives.env,
                &request.custom_env_vars,
            );
            let mut cmd = Command::new("unshare");
            cmd.envs(&env);
            cmd.args(["--net", BASH_EXECUTABLE]);
            cmd.arg(script_path);
            cmd
        }
    } else {
        merge_optimization_and_custom_into_map(&mut env, &directives.env, &request.custom_env_vars);
        let mut cmd = Command::new(BASH_EXECUTABLE);
        cmd.arg(script_path);
        cmd.envs(&env);
        cmd
    };
    command.args(helper_arguments(
        request,
        log_path,
        resolved_proton_path.trim(),
        normalized_steam_client_install_path.trim(),
        &trainer_gamescope,
    ));
    Ok(command)
}

/// Whether the Steam helper's MangoHud config env treats gamescope as active,
/// so `MANGOHUD_CONFIG=read_cfg` is set (with a `mangohud` wrapper).
///
/// Only the helper's own trainer leg runs under that env: Steam starts the
/// game from its launch options, so a game-only run never sets it (YAN-3025).
/// When the helper also starts the trainer, the trainer gamescope decides.
/// The launch preview uses the same gate for `steam_applaunch`.
pub(crate) fn steam_helper_mangohud_read_cfg_gamescope(request: &LaunchRequest) -> bool {
    if request.launch_game_only {
        return false;
    }
    let trainer_gamescope = request.resolved_trainer_gamescope();
    trainer_gamescope.enabled && !should_skip_gamescope(&trainer_gamescope)
}

fn helper_arguments(
    request: &LaunchRequest,
    log_path: &Path,
    resolved_proton_path: &str,
    normalized_steam_client_install_path: &str,
    trainer_gamescope: &GamescopeConfig,
) -> Vec<OsString> {
    let normalized_working_directory =
        normalize_flatpak_host_path(&request.runtime.working_directory);
    let mut arguments = vec![
        "--appid".to_string().into(),
        request.steam.app_id.clone().into(),
        "--compatdata".to_string().into(),
        normalize_flatpak_host_path(&request.steam.compatdata_path).into(),
        "--proton".into(),
        resolved_proton_path.to_string().into(),
        "--steam-client".into(),
        normalized_steam_client_install_path.to_string().into(),
        "--game-exe-name".into(),
        request.game_executable_name().into(),
        "--trainer-path".into(),
        request.trainer_path.clone().into(),
        "--trainer-host-path".into(),
        normalize_flatpak_host_path(&request.trainer_host_path).into(),
        "--trainer-loading-mode".into(),
        request.trainer_loading_mode.as_str().to_string().into(),
        "--log-file".into(),
        log_path.as_os_str().to_owned(),
    ];

    if !normalized_working_directory.trim().is_empty() {
        arguments.push("--working-directory".into());
        arguments.push(normalized_working_directory.into());
    }

    if trainer_gamescope.enabled && !should_skip_gamescope(trainer_gamescope) {
        arguments.push("--gamescope-enabled".into());
        if trainer_gamescope.allow_nested {
            arguments.push("--gamescope-allow-nested".into());
        }
        for arg in build_gamescope_args(trainer_gamescope) {
            arguments.push("--gamescope-arg".into());
            arguments.push(arg.into());
        }
    }

    arguments.extend([
        "--game-startup-delay-seconds".into(),
        DEFAULT_GAME_STARTUP_DELAY_SECONDS.into(),
        "--game-timeout-seconds".into(),
        DEFAULT_GAME_TIMEOUT_SECONDS.into(),
        "--trainer-timeout-seconds".into(),
        DEFAULT_TRAINER_TIMEOUT_SECONDS.into(),
    ]);

    if request.launch_trainer_only {
        arguments.push("--trainer-only".into());
    }

    if request.launch_game_only {
        arguments.push("--game-only".into());
    }

    arguments
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_search_path_drops_only_sandbox_directories() {
        for (search_path, expected) in [
            ("/app/bin:/usr/bin", "/usr/bin"),
            ("/usr/bin:/app:/apps/bin", "/usr/bin:/apps/bin"),
            ("/home/u/bin:/usr/bin", "/home/u/bin:/usr/bin"),
            ("/app/bin", DEFAULT_HOST_PATH),
        ] {
            assert_eq!(host_search_path(search_path), expected, "{search_path}");
        }
    }

    #[test]
    fn the_isolated_host_command_gets_no_sandbox_path_directory() {
        let env = BTreeMap::from([("PATH".to_string(), "/app/bin:/usr/bin".to_string())]);
        let command = build_flatpak_unshare_bash_command(
            Path::new("/run/user/1000/helper.sh"),
            &env,
            &BTreeMap::new(),
        );
        let args: Vec<_> = command.as_std().get_args().collect();
        assert!(
            args.contains(&std::ffi::OsStr::new("--env=PATH=/usr/bin")),
            "{args:?}"
        );
    }
}
