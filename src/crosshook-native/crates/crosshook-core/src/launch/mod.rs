//! Launch orchestration primitives.

use crate::profile::GamescopeConfig;

pub mod catalog;
pub mod command_arguments;
pub mod command_tokens;
pub mod diagnostics;
pub mod env;
pub mod hooks;
pub mod mangohud_presets;
pub mod mod_coexistence;
pub mod optimizations;
pub mod preview;
pub mod request;
pub mod runtime_helpers;
pub mod script_runner;
pub mod session;
#[cfg(test)]
pub(crate) mod test_support;
pub mod trainer_hash;
pub mod trainer_paths;
pub mod watchdog;

pub use catalog::{
    global_catalog, initialize_catalog, load_catalog, OptimizationCatalog, OptimizationEntry,
};
pub use command_arguments::{
    global_catalog as global_command_argument_catalog,
    initialize_catalog as initialize_command_argument_catalog,
    load_catalog as load_command_argument_catalog, resolve_command_arguments,
    resolve_command_arguments_for_method, CommandArgumentCatalog, CommandArgumentEntry,
    CommandArgumentResolveError, ResolvedCommandArguments,
};
pub use command_tokens::{
    highlight_launch_preview, CommandHighlightRole, HighlightedSpan, MAX_PREVIEW_DISPLAY_FIELD_LEN,
    MAX_PREVIEW_FLAG_TOKENS,
};
pub use diagnostics::{
    analyze, should_surface_report, CoexistenceAdvisoryRecord, DiagnosticReport,
};
pub use env::WINE_ENV_VARS_TO_CLEAR;
pub use mod_coexistence::{
    analyze_profile_mod_coexistence, collect_mod_coexistence_launch_warnings,
    MAX_COEXISTENCE_ADVISORY_RECORDS,
};

pub use hooks::{
    build_launch_hook_execution_context, run_post_exit_hooks, run_pre_launch_hooks,
    LaunchHookExecutionContext, DEFAULT_HOOK_TIMEOUT,
};
pub use optimizations::{
    build_steam_launch_options_command, escape_steam_token, is_known_launch_optimization_id,
    resolve_launch_directives, resolve_launch_directives_for_method,
    should_register_gamemode_portal, LaunchDirectives, USE_GAMEMODE_OPTIMIZATION_ID,
};
pub use preview::{build_launch_preview, LaunchPreview};
pub use request::{
    drop_reserved_custom_env, gamescope_wraps_launch, is_inside_gamescope_session, validate,
    validate_all, validate_with_command_probe, CommandProbe, LaunchRequest, LaunchRequestError,
    LaunchValidationIssue, RuntimeLaunchConfig, SteamLaunchConfig, ValidationError,
    ValidationSeverity, METHOD_NATIVE, METHOD_PROTON_RUN, METHOD_STEAM_APPLAUNCH,
};
pub use session::{
    drain_cancel_into_outcome, session_profile_key_for_name, LaunchSessionRegistry, SessionChange,
    SessionId, SessionInfo, SessionKind, SessionObserver, TeardownReason, WatchdogOutcome,
    ANONYMOUS_PROFILE_KEY,
};
pub use trainer_hash::{
    collect_trainer_hash_launch_warnings, launch_issues_from_trainer_hash_outcome,
};
pub use watchdog::{gamescope_watchdog, probe_process_running};

/// Resolves the trainer gamescope config from a game config and an optional trainer override.
///
/// Priority:
/// 1. `trainer_override` when `Some` and `enabled` — returned as-is (cloned).
/// 2. `game` when `enabled` — cloned with `fullscreen` and `borderless` forced to `false`
///    so the trainer window is windowed inside the game's compositor session.
/// 3. [`GamescopeConfig::default`] when the game config is disabled.
pub(crate) fn resolve_trainer_gamescope(
    game: &GamescopeConfig,
    trainer_override: Option<&GamescopeConfig>,
) -> GamescopeConfig {
    if let Some(trainer) = trainer_override.filter(|c| c.enabled) {
        return trainer.clone();
    }

    if game.enabled {
        let mut derived = game.clone();
        derived.fullscreen = false;
        derived.borderless = false;
        return derived;
    }

    GamescopeConfig::default()
}
