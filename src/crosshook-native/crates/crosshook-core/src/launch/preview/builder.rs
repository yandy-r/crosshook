use super::command::{append_preview_steam_command_arguments, build_effective_command_string};
use super::environment::{
    collect_host_environment, collect_runtime_proton_environment, collect_steam_proton_environment,
    inject_mangohud_config_preview_env, merge_custom_preview_env_only,
    merge_optimization_and_custom_preview_env,
};
use super::proton_paths::ResolvedProtonPaths;
use super::sections::{build_cleared_variables, build_trainer_info, resolve_working_directory};
use super::types::{LaunchPreview, PreviewValidation, ResolvedLaunchMethod, UmuDecisionPreview};
use crate::launch::command_arguments::{resolve_command_arguments, CommandArgumentResolveError};
use crate::launch::optimizations::{
    build_steam_launch_options_command, resolve_launch_directives,
    resolve_launch_directives_for_method, LaunchDirectives,
};
use crate::launch::request::{
    is_inside_gamescope_session, validate_all, LaunchRequest, LaunchValidationIssue,
    ValidationError, METHOD_PROTON_RUN, METHOD_STEAM_APPLAUNCH,
};
use crate::launch::runtime_helpers::is_unshare_net_available;
use crate::launch::script_runner::{
    auto_direct_proton_steam_app_id, force_no_umu_for_launch_request, should_use_umu,
    steam_helper_mangohud_read_cfg_gamescope, steam_trainer_request,
};

/// Builds a complete launch preview from a launch request.
///
/// Assembles validation, directives, environment, command, and metadata
/// into a single `LaunchPreview` struct for display in the frontend modal.
///
/// A Steam trainer-only launch runs as its `proton_run` twin
/// ([`steam_trainer_request`]) with umu off, so it is previewed as that twin;
/// validation still checks the Steam request the user launches.
pub fn build_launch_preview(request: &LaunchRequest) -> Result<LaunchPreview, String> {
    build_launch_preview_with(request, crate::platform::is_flatpak())
}

pub(super) fn build_launch_preview_with(
    request: &LaunchRequest,
    flatpak: bool,
) -> Result<LaunchPreview, String> {
    let validation_issues = validate_all(request);
    if force_no_umu_for_launch_request(request) {
        build_preview(
            &steam_trainer_request(request),
            validation_issues,
            /*force_no_umu=*/ true,
            flatpak,
        )
    } else {
        build_preview(
            request,
            validation_issues,
            /*force_no_umu=*/ false,
            flatpak,
        )
    }
}

/// Builds the preview of the request that executes. `force_no_umu` mirrors
/// the builders' umu opt-out for that request.
fn build_preview(
    request: &LaunchRequest,
    validation_issues: Vec<LaunchValidationIssue>,
    force_no_umu: bool,
    flatpak: bool,
) -> Result<LaunchPreview, String> {
    let resolved_method = ResolvedLaunchMethod::from_request(request);
    let gamescope_config = request.effective_gamescope_config();

    let inside_gamescope_session = is_inside_gamescope_session();
    // The native builder runs the game directly: it never wraps it in gamescope.
    let gamescope_supported = resolved_method != ResolvedLaunchMethod::Native;
    let gamescope_active = gamescope_supported
        && gamescope_config.enabled
        && (gamescope_config.allow_nested || !inside_gamescope_session);
    // The Proton paths the builder runs with (none for native).
    let proton_paths = match resolved_method {
        ResolvedLaunchMethod::ProtonRun => {
            Some(ResolvedProtonPaths::for_proton_run(request, force_no_umu))
        }
        ResolvedLaunchMethod::SteamApplaunch => {
            Some(ResolvedProtonPaths::for_steam_applaunch(request))
        }
        ResolvedLaunchMethod::Native => None,
    };

    let (resolved_argument_tokens, command_arguments_error) =
        resolve_preview_command_arguments(request);

    // Resolve launch directives (wrappers + optimization env).
    // `steam_applaunch` uses the same optimization catalog as `proton_run` for Steam Launch Options,
    // without going through `resolve_launch_directives` (which is proton_run-only on the request).
    // This can fail independently of validation (e.g., missing wrapper binary).
    // A trainer-only launch applies no launch optimizations: the trainer
    // builder adds no optimization wrapper, optimization env or MangoHud
    // config env (they stay game-only), so the preview resolves none either.
    let (directives, mut directives_error) = match request.resolved_method() {
        _ if request.launch_trainer_only => (Some(LaunchDirectives::default()), None),
        METHOD_STEAM_APPLAUNCH => match resolve_launch_directives_for_method(
            &request.optimizations.enabled_option_ids,
            METHOD_PROTON_RUN,
        ) {
            Ok(d) => (Some(d), None),
            Err(e) => (None, Some(e.to_string())),
        },
        _ => match resolve_launch_directives(request) {
            Ok(d) => (Some(d), None),
            Err(e) => (None, Some(e.to_string())),
        },
    };

    if let Some(error) = command_arguments_error {
        append_preview_error(&mut directives_error, error);
    }

    let argument_tokens = resolved_argument_tokens.as_deref();

    let wrappers_had_mangohud = directives
        .as_ref()
        .is_some_and(|d| d.wrappers.iter().any(|w| w.trim() == "mangohud"));
    let gamescope_decision = super::details::build_gamescope_decision(
        &gamescope_config,
        gamescope_supported,
        gamescope_active,
        inside_gamescope_session,
        gamescope_active && wrappers_had_mangohud,
    );

    // Environment and command depend on successful directive resolution.
    let (environment, wrappers, wrapper_details, effective_command) = match &directives {
        Some(directives) => {
            // Trainer-only: the trainer builder's one wrapper is `unshare --net`
            // under network isolation (its directives are empty).
            let effective_wrappers = if request.launch_trainer_only
                && request.network_isolation
                && is_unshare_net_available()
            {
                let mut w = vec!["unshare".to_string(), "--net".to_string()];
                w.extend(directives.wrappers.iter().cloned());
                w
            } else {
                directives.wrappers.clone()
            };

            let mut env = Vec::new();
            collect_host_environment(
                &mut env,
                flatpak && resolved_method != ResolvedLaunchMethod::Native,
            );
            match (resolved_method, &proton_paths) {
                (ResolvedLaunchMethod::SteamApplaunch, Some(paths)) => {
                    collect_steam_proton_environment(paths, &mut env);
                    merge_optimization_and_custom_preview_env(request, directives, &mut env);
                }
                (ResolvedLaunchMethod::ProtonRun, Some(paths)) => {
                    collect_runtime_proton_environment(request, paths, &mut env);
                    merge_optimization_and_custom_preview_env(request, directives, &mut env);
                }
                _ => {
                    merge_custom_preview_env_only(request, &mut env);
                }
            }
            // Neither the trainer nor the native builder sets MangoHud config env.
            if !request.launch_trainer_only && resolved_method != ResolvedLaunchMethod::Native {
                // The Steam helper keys `read_cfg` off its own gate (YAN-3025).
                let read_cfg_gamescope = if resolved_method == ResolvedLaunchMethod::SteamApplaunch
                {
                    steam_helper_mangohud_read_cfg_gamescope(request)
                } else {
                    gamescope_active
                };
                inject_mangohud_config_preview_env(
                    &mut env,
                    request,
                    read_cfg_gamescope,
                    wrappers_had_mangohud,
                );
            }
            let effective_command = match build_effective_command_string(
                request,
                resolved_method,
                &effective_wrappers,
                &gamescope_config,
                gamescope_active,
                argument_tokens,
                force_no_umu,
            ) {
                Ok(command) => Some(command),
                Err(error) => {
                    append_preview_error(&mut directives_error, error);
                    None
                }
            };
            let wrapper_details = if resolved_method == ResolvedLaunchMethod::Native {
                Vec::new()
            } else {
                super::details::build_wrapper_details(&super::details::WrapperDetailInputs {
                    launch_trainer_only: request.launch_trainer_only,
                    network_isolation: request.network_isolation,
                    unshare_available: is_unshare_net_available(),
                    wrapper_origins: &directives.wrapper_origins,
                    gamescope_config: &gamescope_config,
                    gamescope_decision: &gamescope_decision,
                })
            };
            (
                Some(env),
                Some(effective_wrappers),
                Some(wrapper_details),
                effective_command,
            )
        }
        None => (None, None, None, None),
    };

    // Steam launch options (for copy/paste); may still be computed when directive resolution failed
    // so errors surface consistently with the standalone Steam options panel.
    let gamescope_param = if gamescope_config.enabled {
        Some(gamescope_config)
    } else {
        None
    };
    let steam_launch_options = if resolved_method == ResolvedLaunchMethod::SteamApplaunch {
        match build_steam_launch_options_command(
            &request.optimizations.enabled_option_ids,
            &request.custom_env_vars,
            gamescope_param.as_ref(),
        )
        .map(|command| append_preview_steam_command_arguments(command, argument_tokens))
        {
            Ok(command) => Some(command),
            Err(error) => {
                append_preview_error(&mut directives_error, error.to_string());
                None
            }
        }
    } else {
        None
    };

    // These sections are independent of directive resolution.
    let proton_setup = proton_paths
        .as_ref()
        .map(ResolvedProtonPaths::to_proton_setup);
    let trainer = build_trainer_info(request, resolved_method.as_str());
    let cleared_variables = build_cleared_variables(
        request,
        resolved_method.as_str(),
        environment.iter().flatten().map(|var| var.key.as_str()),
        flatpak,
    );
    let working_directory = resolve_working_directory(request, resolved_method.as_str());
    let generated_at = chrono::Utc::now().to_rfc3339();

    let umu_decision = if resolved_method == ResolvedLaunchMethod::ProtonRun {
        Some(build_umu_decision_preview(request, force_no_umu))
    } else {
        None
    };

    let mut preview = LaunchPreview {
        resolved_method,
        validation: PreviewValidation {
            issues: validation_issues,
        },
        environment,
        cleared_variables,
        wrappers,
        wrapper_details,
        effective_command,
        directives_error,
        steam_launch_options,
        proton_setup,
        working_directory,
        game_executable: request.game_path.trim().to_string(),
        game_executable_name: request.game_executable_name(),
        trainer,
        generated_at,
        display_text: String::new(),
        gamescope_active,
        gamescope_decision,
        umu_decision,
    };

    preview.display_text = preview.to_display_toml();
    Ok(preview)
}

/// Builds the diagnostic `umu_decision` field for `proton_run` previews.
fn build_umu_decision_preview(request: &LaunchRequest, force_no_umu: bool) -> UmuDecisionPreview {
    use crate::settings::UmuPreference;
    let requested = request.umu_preference;
    let (will_use_umu, umu_run_path) = should_use_umu(request, force_no_umu);
    let reason = match (requested, umu_run_path.as_deref(), will_use_umu) {
        _ if force_no_umu => {
            "Steam trainer — direct Proton on the Steam prefix; umu is always off for Steam trainers"
                .to_string()
        }
        (_, _, true) => format!(
            "using umu-run at {}",
            umu_run_path.as_deref().unwrap_or("<unknown>")
        ),
        (UmuPreference::Proton, _, false) => {
            "preference = Proton — direct Proton always".to_string()
        }
        (UmuPreference::Auto, _, false) => match auto_direct_proton_steam_app_id(request) {
            Some(app_id) => format!(
                "preference = Auto, Steam app {app_id} in a Steam compatdata prefix and this Proton ships protonfixes — direct Proton, so GE-Proton/UMU-Proton protonfixes apply gamefixes-steam/{app_id} and the game keeps its app ID (umu-run would apply only gamefixes-umu/umu-{app_id}); choose Umu to force umu-run"
            ),
            None => "preference = Auto but umu-run was not found on the backend PATH — falling back to direct Proton".to_string(),
        },
        (UmuPreference::Umu, None, false) => {
            "preference = Umu but umu-run was not found on the backend PATH".to_string()
        }
        (UmuPreference::Umu, Some(_), false) => {
            "preference = Umu and umu-run found, but should_use_umu returned false (bug)"
                .to_string()
        }
    };
    let app_id = crate::launch::script_runner::resolve_steam_app_id_for_umu(request);
    let csv_coverage = crate::umu_database::check_coverage(app_id, Some("steam"));
    UmuDecisionPreview {
        requested_preference: requested,
        umu_run_path_on_backend_path: umu_run_path,
        will_use_umu,
        reason,
        csv_coverage,
        // A GAMEID applies only when umu-run runs the launch (never for a
        // Steam trainer, nor on direct Proton).
        gameid_resolution: will_use_umu
            .then(|| request.resolved_umu_game_id.clone())
            .flatten(),
    }
}

fn append_preview_error(target: &mut Option<String>, message: String) {
    match target {
        Some(existing) => {
            if existing != &message {
                existing.push('\n');
                existing.push_str(&message);
            }
        }
        None => *target = Some(message),
    }
}

fn resolve_preview_command_arguments(
    request: &LaunchRequest,
) -> (Option<Vec<String>>, Option<String>) {
    if request.launch_trainer_only || request.command_arguments.is_empty() {
        return (None, None);
    }

    match resolve_command_arguments(request) {
        Ok(resolved) if resolved.is_empty() => (None, None),
        Ok(resolved) => (Some(resolved.tokens), None),
        Err(error) => (None, Some(command_argument_preview_error(error))),
    }
}

fn command_argument_preview_error(error: CommandArgumentResolveError) -> String {
    command_argument_resolve_error(error).to_string()
}

fn command_argument_resolve_error(error: CommandArgumentResolveError) -> ValidationError {
    match error {
        CommandArgumentResolveError::Unknown(argument_id) => {
            ValidationError::UnknownCommandArgument(argument_id)
        }
        CommandArgumentResolveError::Duplicate(argument_id) => {
            ValidationError::DuplicateCommandArgument(argument_id)
        }
        CommandArgumentResolveError::NotSupportedForMethod {
            argument_id,
            method,
        } => ValidationError::CommandArgumentNotSupportedForMethod {
            argument_id,
            method,
        },
        CommandArgumentResolveError::Incompatible { first, second } => {
            ValidationError::IncompatibleCommandArguments { first, second }
        }
        CommandArgumentResolveError::UnsupportedLaunchMethod(method) => {
            ValidationError::CommandArgumentsUnsupportedForMethod(method)
        }
    }
}
