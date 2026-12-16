mod error;
mod error_text;
mod from_profile;
mod issues;
mod models;
mod path_probe;
mod validation;

#[cfg(test)]
mod tests;

pub use error::ValidationError;
pub use from_profile::LaunchRequestError;
pub use issues::{LaunchValidationIssue, ValidationSeverity};
pub use models::{
    gamescope_wraps_launch, is_inside_gamescope_session, LaunchCommandArgumentsRequest,
    LaunchOptimizationsRequest, LaunchRequest, RuntimeLaunchConfig, SteamLaunchConfig,
    UmuGameIdLookupKey, UmuGameIdResolution, UmuGameIdResolutionSource, METHOD_NATIVE,
    METHOD_PROTON_RUN, METHOD_STEAM_APPLAUNCH,
};
pub(crate) use validation::check_custom_env_entry;
pub use validation::{
    drop_reserved_custom_env, validate, validate_all, validate_with_command_probe, CommandProbe,
};
