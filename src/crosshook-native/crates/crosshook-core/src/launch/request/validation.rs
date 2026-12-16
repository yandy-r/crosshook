use super::error::ValidationError;
use super::issues::{LaunchValidationIssue, ValidationSeverity};
use super::models::{
    is_inside_gamescope_session, looks_like_windows_executable, LaunchRequest, METHOD_NATIVE,
    METHOD_PROTON_RUN, METHOD_STEAM_APPLAUNCH,
};
use super::path_probe::{
    path_exists_visible_or_host, path_is_file_visible_or_host, require_directory,
    require_executable_file,
};
use crate::launch::command_arguments::resolve_command_arguments_for_method;
use crate::launch::optimizations::{
    is_command_available, resolve_launch_directives, resolve_launch_directives_for_method,
};
use crate::platform::is_shell_identifier;
use crate::profile::GamescopeConfig;
use crate::protondb::is_reserved_env_key;

const MAX_COMMAND_ARGUMENT_TOKEN_LEN: usize = 512;
const MAX_COMMAND_ARGUMENT_TOKENS: usize = 64;

/// Removes every runtime-reserved key ([`is_reserved_env_key`]) from the
/// request's `custom_env_vars` and returns one warning per dropped key.
///
/// A profile edited by hand, imported, or saved before the editor rule existed
/// can still hold such a key. The launch drops it with a warning instead of
/// refusing to start (YAN-2822). Call this before building any command.
pub fn drop_reserved_custom_env(request: &mut LaunchRequest) -> Vec<LaunchValidationIssue> {
    let reserved: Vec<String> = request
        .custom_env_vars
        .keys()
        .filter(|key| is_reserved_env_key(key))
        .cloned()
        .collect();
    reserved
        .into_iter()
        .map(|key| {
            request.custom_env_vars.remove(&key);
            ValidationError::CustomEnvVarReservedKey(key.trim().to_string()).issue()
        })
        .collect()
}

/// Validates one non-reserved custom env entry. Reserved keys are not an
/// error: [`drop_reserved_custom_env`] removes them before the launch. The
/// profile write gate (`crate::profile::gate_custom_env`) applies the same
/// rules.
pub(crate) fn check_custom_env_entry(key: &str, value: &str) -> Result<(), ValidationError> {
    let trimmed_key = key.trim();
    if trimmed_key.is_empty() {
        return Err(ValidationError::CustomEnvVarKeyEmpty);
    }
    if key.contains('=') {
        return Err(ValidationError::CustomEnvVarKeyContainsEquals);
    }
    if key.contains('\0') {
        return Err(ValidationError::CustomEnvVarKeyContainsNul);
    }
    // Checked on the key as stored. Deserialized requests arrive trimmed
    // (YAN-1520); a padded key here could only come from code that built the
    // request, and would name a different variable on each launch path.
    if !is_shell_identifier(key) {
        return Err(ValidationError::CustomEnvVarKeyInvalidName(key.to_string()));
    }
    if value.contains('\0') {
        return Err(ValidationError::CustomEnvVarValueContainsNul);
    }
    Ok(())
}

fn validate_custom_env(request: &LaunchRequest) -> Result<(), ValidationError> {
    for (key, value) in &request.custom_env_vars {
        if !is_reserved_env_key(key) {
            check_custom_env_entry(key, value)?;
        }
    }
    Ok(())
}

/// Reports each reserved key as the warning the launch will raise when it
/// drops it, and every other invalid entry as its error.
fn collect_custom_env_issues(request: &LaunchRequest, issues: &mut Vec<LaunchValidationIssue>) {
    for (key, value) in &request.custom_env_vars {
        let result = if is_reserved_env_key(key) {
            Err(ValidationError::CustomEnvVarReservedKey(
                key.trim().to_string(),
            ))
        } else {
            check_custom_env_entry(key, value)
        };
        if let Err(err) = result {
            issues.push(err.issue());
        }
    }
}

fn command_argument_token_has_control_character(token: &str) -> bool {
    token.contains('\0') || token.chars().any(char::is_control)
}

fn validate_command_argument_token_length(token: &str) -> Result<(), ValidationError> {
    if token.len() > MAX_COMMAND_ARGUMENT_TOKEN_LEN {
        return Err(ValidationError::CommandArgumentTokenTooLong {
            max_len: MAX_COMMAND_ARGUMENT_TOKEN_LEN,
        });
    }
    Ok(())
}

fn validate_custom_command_argument_token(token: &str) -> Result<(), ValidationError> {
    if token.trim().is_empty() {
        return Err(ValidationError::CommandArgumentCustomTokenEmpty);
    }
    if command_argument_token_has_control_character(token) {
        return Err(ValidationError::CommandArgumentCustomTokenContainsControlCharacter);
    }
    validate_command_argument_token_length(token)
}

fn validate_resolved_command_argument_tokens(tokens: &[String]) -> Result<(), ValidationError> {
    if tokens.len() > MAX_COMMAND_ARGUMENT_TOKENS {
        return Err(ValidationError::CommandArgumentTokenCountExceeded {
            max_count: MAX_COMMAND_ARGUMENT_TOKENS,
        });
    }

    for token in tokens {
        validate_command_argument_token_length(token)?;
    }

    Ok(())
}

fn validate_command_arguments(request: &LaunchRequest) -> Result<(), ValidationError> {
    if request.command_arguments.is_empty() || request.launch_trainer_only {
        return Ok(());
    }

    let method = request.resolved_method();
    if method == METHOD_NATIVE {
        return Err(ValidationError::CommandArgumentsUnsupportedForMethod(
            method.to_string(),
        ));
    }

    for custom_arg in &request.command_arguments.custom_args {
        validate_custom_command_argument_token(custom_arg)?;
    }

    let resolved = resolve_command_arguments_for_method(
        &request.command_arguments.enabled_argument_ids,
        &request.command_arguments.custom_args,
        method,
    )
    .map_err(ValidationError::from)?;

    validate_resolved_command_argument_tokens(&resolved.tokens)
}

fn collect_command_argument_issues(
    request: &LaunchRequest,
    issues: &mut Vec<LaunchValidationIssue>,
) {
    if request.command_arguments.is_empty() || request.launch_trainer_only {
        return;
    }

    let method = request.resolved_method();
    if method == METHOD_NATIVE {
        issues.push(
            ValidationError::CommandArgumentsUnsupportedForMethod(method.to_string()).issue(),
        );
        return;
    }

    for custom_arg in &request.command_arguments.custom_args {
        if let Err(err) = validate_custom_command_argument_token(custom_arg) {
            issues.push(err.issue());
        }
    }

    match resolve_command_arguments_for_method(
        &request.command_arguments.enabled_argument_ids,
        &request.command_arguments.custom_args,
        method,
    ) {
        Ok(resolved) => {
            if let Err(err) = validate_resolved_command_argument_tokens(&resolved.tokens) {
                issues.push(err.issue());
            }
        }
        Err(err) => issues.push(ValidationError::from(err).issue()),
    }
}

/// Every gamescope problem of `config` for `request`, in report order.
///
/// The preview (`validate_all`) reports all of them; the strict launch gate
/// (`validate`) fails on the first `Fatal` one. `command_available` answers
/// whether a host tool is installed.
fn gamescope_errors(
    request: &LaunchRequest,
    config: &GamescopeConfig,
    command_available: CommandProbe,
) -> Vec<ValidationError> {
    let method = request.resolved_method();
    if method != METHOD_PROTON_RUN && method != METHOD_STEAM_APPLAUNCH {
        return vec![ValidationError::GamescopeNotSupportedForMethod(
            method.to_string(),
        )];
    }

    let mut errors = Vec::new();
    if !command_available("gamescope") {
        errors.push(ValidationError::GamescopeBinaryMissing);
    }

    if config.internal_width.is_some() != config.internal_height.is_some() {
        errors.push(ValidationError::GamescopeResolutionPairIncomplete {
            pair: "internal".into(),
        });
    }

    if config.output_width.is_some() != config.output_height.is_some() {
        errors.push(ValidationError::GamescopeResolutionPairIncomplete {
            pair: "output".into(),
        });
    }

    if let Some(v) = config.fsr_sharpness {
        if v > 20 {
            errors.push(ValidationError::GamescopeFsrSharpnessOutOfRange(v));
        }
    }

    if config.fullscreen && config.borderless {
        errors.push(ValidationError::GamescopeFullscreenBorderlessConflict);
    }

    if is_inside_gamescope_session() && !config.allow_nested {
        errors.push(ValidationError::GamescopeNestedSession);
    }
    errors
}

fn collect_gamescope_issues(
    request: &LaunchRequest,
    config: &GamescopeConfig,
    issues: &mut Vec<LaunchValidationIssue>,
) {
    issues.extend(
        gamescope_errors(request, config, is_command_available)
            .iter()
            .map(ValidationError::issue),
    );
}

/// Fails on the first `Fatal` gamescope problem of the effective config, the
/// same set `validate_all` reports as fatal. Warnings (a nested session) pass.
fn validate_gamescope(
    request: &LaunchRequest,
    command_available: CommandProbe,
) -> Result<(), ValidationError> {
    let config = request.effective_gamescope_config();
    if !config.enabled {
        return Ok(());
    }
    match gamescope_errors(request, &config, command_available)
        .into_iter()
        .find(|error| error.severity() == ValidationSeverity::Fatal)
    {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

pub fn validate_all(request: &LaunchRequest) -> Vec<LaunchValidationIssue> {
    let method_trimmed = request.method.trim();
    if !method_trimmed.is_empty()
        && method_trimmed != METHOD_STEAM_APPLAUNCH
        && method_trimmed != METHOD_PROTON_RUN
        && method_trimmed != METHOD_NATIVE
    {
        return vec![ValidationError::UnsupportedMethod(method_trimmed.to_string()).issue()];
    }

    let mut issues = Vec::new();
    collect_custom_env_issues(request, &mut issues);
    collect_command_argument_issues(request, &mut issues);
    match request.resolved_method() {
        METHOD_STEAM_APPLAUNCH => collect_steam_issues(request, &mut issues),
        METHOD_PROTON_RUN => collect_proton_issues(request, &mut issues),
        METHOD_NATIVE => collect_native_issues(request, &mut issues),
        other => issues.push(ValidationError::UnsupportedMethod(other.to_string()).issue()),
    }
    let gamescope_config = request.effective_gamescope_config();
    if gamescope_config.enabled {
        collect_gamescope_issues(request, &gamescope_config, &mut issues);
    }
    issues
}

/// Answers whether a host tool is installed, like
/// [`is_command_available`].
pub type CommandProbe = fn(&str) -> bool;

/// The strict launch gate: fails on the first `Fatal` problem of `request`,
/// gamescope included.
pub fn validate(request: &LaunchRequest) -> Result<(), ValidationError> {
    validate_with_command_probe(request, is_command_available)
}

/// [`validate`] with an injected host-tool probe for the gamescope binary
/// check (a test seam for callers whose tests cannot reach the core's own
/// search-path override).
pub fn validate_with_command_probe(
    request: &LaunchRequest,
    command_available: CommandProbe,
) -> Result<(), ValidationError> {
    match request.method.trim() {
        "" | METHOD_STEAM_APPLAUNCH | METHOD_PROTON_RUN | METHOD_NATIVE => {}
        value => return Err(ValidationError::UnsupportedMethod(value.to_string())),
    }

    validate_custom_env(request)?;
    validate_command_arguments(request)?;

    match request.resolved_method() {
        METHOD_STEAM_APPLAUNCH => validate_steam_applaunch(request),
        METHOD_PROTON_RUN => validate_proton_run(request),
        METHOD_NATIVE => validate_native(request),
        other => Err(ValidationError::UnsupportedMethod(other.to_string())),
    }?;

    validate_gamescope(request, command_available)
}

fn validate_steam_applaunch(request: &LaunchRequest) -> Result<(), ValidationError> {
    require_game_path_if_needed(request, false)?;
    require_trainer_paths_if_needed(request)?;

    if request.steam.app_id.trim().is_empty() {
        return Err(ValidationError::SteamAppIdRequired);
    }

    require_directory(
        request.steam.compatdata_path.trim(),
        ValidationError::SteamCompatDataPathRequired,
        ValidationError::SteamCompatDataPathMissing,
        ValidationError::SteamCompatDataPathNotDirectory,
    )?;

    require_executable_file(
        request.steam.proton_path.trim(),
        ValidationError::SteamProtonPathRequired,
        ValidationError::SteamProtonPathMissing,
        ValidationError::SteamProtonPathNotExecutable,
    )?;

    if request.steam.steam_client_install_path.trim().is_empty() {
        return Err(ValidationError::SteamClientInstallPathRequired);
    }

    if !request.launch_trainer_only {
        // Align with `build_steam_launch_options_command`: steam_applaunch uses the same
        // optimization IDs as `proton_run` for the Launch Options prefix (unknown IDs,
        // conflicts, PATH deps). Trainer-only launches intentionally ignore the game's
        // optimization wrapper stack to match exported trainer launchers.
        resolve_launch_directives_for_method(
            &request.optimizations.enabled_option_ids,
            METHOD_PROTON_RUN,
        )?;
    }

    Ok(())
}

fn validate_proton_run(request: &LaunchRequest) -> Result<(), ValidationError> {
    require_game_path_if_needed(request, true)?;
    require_trainer_paths_if_needed(request)?;

    require_directory(
        request.runtime.prefix_path.trim(),
        ValidationError::RuntimePrefixPathRequired,
        ValidationError::RuntimePrefixPathMissing,
        ValidationError::RuntimePrefixPathNotDirectory,
    )?;

    require_executable_file(
        request.runtime.proton_path.trim(),
        ValidationError::RuntimeProtonPathRequired,
        ValidationError::RuntimeProtonPathMissing,
        ValidationError::RuntimeProtonPathNotExecutable,
    )?;

    if !request.launch_trainer_only {
        resolve_launch_directives(request)?;
    }

    Ok(())
}

fn validate_native(request: &LaunchRequest) -> Result<(), ValidationError> {
    if request.launch_trainer_only {
        return Err(ValidationError::NativeTrainerLaunchUnsupported);
    }

    require_game_path_if_needed(request, true)?;

    if looks_like_windows_executable(&request.game_path) {
        return Err(ValidationError::NativeWindowsExecutableNotSupported);
    }

    reject_launch_optimizations_for_method(request, METHOD_NATIVE)?;

    Ok(())
}

fn collect_steam_issues(request: &LaunchRequest, issues: &mut Vec<LaunchValidationIssue>) {
    if let Err(e) = require_game_path_if_needed(request, false) {
        issues.push(e.issue());
    }
    if let Err(e) = require_trainer_paths_if_needed(request) {
        issues.push(e.issue());
    }

    if request.steam.app_id.trim().is_empty() {
        issues.push(ValidationError::SteamAppIdRequired.issue());
    }

    if let Err(e) = require_directory(
        request.steam.compatdata_path.trim(),
        ValidationError::SteamCompatDataPathRequired,
        ValidationError::SteamCompatDataPathMissing,
        ValidationError::SteamCompatDataPathNotDirectory,
    ) {
        issues.push(e.issue());
    }

    if let Err(e) = require_executable_file(
        request.steam.proton_path.trim(),
        ValidationError::SteamProtonPathRequired,
        ValidationError::SteamProtonPathMissing,
        ValidationError::SteamProtonPathNotExecutable,
    ) {
        issues.push(e.issue());
    }

    if request.steam.steam_client_install_path.trim().is_empty() {
        issues.push(ValidationError::SteamClientInstallPathRequired.issue());
    }

    if !request.launch_trainer_only {
        if let Err(e) = resolve_launch_directives_for_method(
            &request.optimizations.enabled_option_ids,
            METHOD_PROTON_RUN,
        ) {
            issues.push(e.issue());
        }
    }

    if request.network_isolation
        && launches_trainer(request)
        && !crate::launch::runtime_helpers::is_unshare_net_available()
    {
        issues.push(ValidationError::UnshareNetUnavailable.issue());
    }
}

fn collect_proton_issues(request: &LaunchRequest, issues: &mut Vec<LaunchValidationIssue>) {
    if let Err(e) = require_game_path_if_needed(request, true) {
        issues.push(e.issue());
    }
    if let Err(e) = require_trainer_paths_if_needed(request) {
        issues.push(e.issue());
    }

    if let Err(e) = require_directory(
        request.runtime.prefix_path.trim(),
        ValidationError::RuntimePrefixPathRequired,
        ValidationError::RuntimePrefixPathMissing,
        ValidationError::RuntimePrefixPathNotDirectory,
    ) {
        issues.push(e.issue());
    }

    if let Err(e) = require_executable_file(
        request.runtime.proton_path.trim(),
        ValidationError::RuntimeProtonPathRequired,
        ValidationError::RuntimeProtonPathMissing,
        ValidationError::RuntimeProtonPathNotExecutable,
    ) {
        issues.push(e.issue());
    }

    if !request.launch_trainer_only {
        if let Err(e) = resolve_launch_directives(request) {
            issues.push(e.issue());
        }
    }

    if request.network_isolation
        && launches_trainer(request)
        && !crate::launch::runtime_helpers::is_unshare_net_available()
    {
        issues.push(ValidationError::UnshareNetUnavailable.issue());
    }
}

fn collect_native_issues(request: &LaunchRequest, issues: &mut Vec<LaunchValidationIssue>) {
    if request.launch_trainer_only {
        issues.push(ValidationError::NativeTrainerLaunchUnsupported.issue());
    }

    if let Err(e) = require_game_path_if_needed(request, true) {
        issues.push(e.issue());
    }

    if looks_like_windows_executable(&request.game_path) {
        issues.push(ValidationError::NativeWindowsExecutableNotSupported.issue());
    }

    if let Err(e) = reject_launch_optimizations_for_method(request, METHOD_NATIVE) {
        issues.push(e.issue());
    }
}

fn reject_launch_optimizations_for_method(
    request: &LaunchRequest,
    method: &str,
) -> Result<(), ValidationError> {
    if request.optimizations.enabled_option_ids.is_empty() {
        return Ok(());
    }

    Err(ValidationError::LaunchOptimizationsUnsupportedForMethod(
        method.to_string(),
    ))
}

fn require_game_path_if_needed(
    request: &LaunchRequest,
    must_exist: bool,
) -> Result<(), ValidationError> {
    if request.launch_trainer_only {
        return Ok(());
    }

    let game_path = request.game_path.trim();
    if game_path.is_empty() {
        return Err(ValidationError::GamePathRequired);
    }

    if must_exist {
        if !path_exists_visible_or_host(&request.game_path) {
            return Err(ValidationError::GamePathMissing);
        }
        if !path_is_file_visible_or_host(&request.game_path) {
            return Err(ValidationError::GamePathNotFile);
        }
    }

    Ok(())
}

/// Whether `request` starts a trainer: a trainer-only request, or a request
/// with neither phase flag (the whole launch, as Dry-run previews it) of a
/// profile that has a trainer. A game-only request never does, and neither
/// does the whole launch of a profile without a trainer (YAN-3233).
fn launches_trainer(request: &LaunchRequest) -> bool {
    if request.launch_game_only {
        return false;
    }
    request.launch_trainer_only
        || !request.trainer_path.trim().is_empty()
        || !request.trainer_host_path.trim().is_empty()
}

fn require_trainer_paths_if_needed(request: &LaunchRequest) -> Result<(), ValidationError> {
    if !launches_trainer(request) {
        return Ok(());
    }

    if request.trainer_path.trim().is_empty() {
        return Err(ValidationError::TrainerPathRequired);
    }

    let trainer_host_path = request.trainer_host_path.trim();
    if trainer_host_path.is_empty() {
        return Err(ValidationError::TrainerHostPathRequired);
    }

    if !path_exists_visible_or_host(&request.trainer_host_path) {
        return Err(ValidationError::TrainerHostPathMissing);
    }
    if !path_is_file_visible_or_host(&request.trainer_host_path) {
        return Err(ValidationError::TrainerHostPathNotFile);
    }

    Ok(())
}
