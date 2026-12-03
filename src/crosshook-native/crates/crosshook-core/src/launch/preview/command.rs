use super::super::optimizations::{build_steam_launch_options_command, escape_steam_token};
use super::super::request::LaunchRequest;
use super::super::runtime_helpers::{build_gamescope_args, ProtonInvocation};
use super::super::script_runner::{resolve_launch_proton_path, should_use_umu};
use super::types::ResolvedLaunchMethod;
use crate::launch::trainer_paths::build_staged_trainer_path;
use crate::platform::normalize_flatpak_host_path;
use crate::profile::{GamescopeConfig, TrainerLoadingMode};

/// Builds a human-readable command string showing the effective launch command.
/// `force_no_umu` mirrors the builders' umu opt-out for this request.
pub(super) fn build_effective_command_string(
    request: &LaunchRequest,
    method: ResolvedLaunchMethod,
    effective_wrappers: &[String],
    gamescope_config: &GamescopeConfig,
    gamescope_active: bool,
    resolved_argument_tokens: Option<&[String]>,
    force_no_umu: bool,
) -> Result<String, String> {
    match method {
        ResolvedLaunchMethod::ProtonRun => {
            let mut parts: Vec<String> = Vec::new();
            let (use_umu, umu_run_path) = should_use_umu(request, force_no_umu);

            if gamescope_active {
                // Apply MangoHud → mangoapp swap: if wrappers contain "mangohud", remove it and
                // add "--mangoapp" to the gamescope args instead.
                let mut gamescope_args = build_gamescope_args(gamescope_config);
                let wrappers_without_mangohud: Vec<String> = effective_wrappers
                    .iter()
                    .filter(|w| *w != "mangohud")
                    .cloned()
                    .collect();
                let had_mangohud = wrappers_without_mangohud.len() != effective_wrappers.len();
                if had_mangohud {
                    gamescope_args.push("--mangoapp".to_string());
                }

                parts.push("gamescope".to_string());
                parts.extend(gamescope_args);
                parts.push("--".to_string());
                for wrapper in &wrappers_without_mangohud {
                    parts.push(wrapper.clone());
                }
            } else {
                for wrapper in effective_wrappers {
                    parts.push(wrapper.to_string());
                }
            }

            if use_umu {
                parts.push(umu_run_path.unwrap_or_default());
            } else {
                // The Proton the builders run: under Flatpak a matching
                // user-local compat tool replaces the configured one.
                parts.push(resolve_launch_proton_path(
                    request.runtime.proton_path.trim(),
                    request.steam.steam_client_install_path.trim(),
                ));
                if let ProtonInvocation::Direct(verb) =
                    ProtonInvocation::for_target(false, request.launch_trainer_only)
                {
                    parts.push(verb.as_str().to_string());
                }
            }
            if request.launch_trainer_only {
                parts.push(resolve_trainer_launch_path_for_preview(request));
            } else {
                parts.push(
                    normalize_flatpak_host_path(&request.game_path)
                        .trim()
                        .to_string(),
                );
                if let Some(tokens) = resolved_argument_tokens {
                    parts.extend(tokens.iter().cloned());
                }
            }
            Ok(parts.join(" "))
        }
        ResolvedLaunchMethod::SteamApplaunch => {
            let gs = if gamescope_config.enabled {
                Some(gamescope_config)
            } else {
                None
            };
            build_steam_launch_options_command(
                &request.optimizations.enabled_option_ids,
                &request.custom_env_vars,
                gs,
            )
            .map(|command| {
                append_preview_steam_command_arguments(command, resolved_argument_tokens)
            })
            .map_err(|error| error.to_string())
        }
        ResolvedLaunchMethod::Native => Ok(normalize_flatpak_host_path(&request.game_path)
            .trim()
            .to_string()),
    }
}

pub(super) fn resolve_trainer_launch_path_for_preview(request: &LaunchRequest) -> String {
    match request.trainer_loading_mode {
        TrainerLoadingMode::SourceDirectory => {
            normalize_flatpak_host_path(&request.trainer_host_path)
                .trim()
                .to_string()
        }
        TrainerLoadingMode::CopyToPrefix => {
            build_staged_trainer_path(request.trainer_host_path.as_str())
                .unwrap_or_else(|| request.trainer_host_path.trim().to_string())
        }
    }
}

pub(super) fn append_preview_steam_command_arguments(
    mut command: String,
    resolved_argument_tokens: Option<&[String]>,
) -> String {
    if let Some(tokens) = resolved_argument_tokens {
        for token in tokens {
            command.push(' ');
            command.push_str(&escape_steam_token(token));
        }
    }
    command
}
