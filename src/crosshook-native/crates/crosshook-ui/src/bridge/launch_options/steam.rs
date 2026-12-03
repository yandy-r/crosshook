//! The Steam Options sub-tab's preview: the launch options line from
//! `LaunchService::steam_launch_options_command` (the call Classic's
//! `build_steam_launch_options_command` makes) and the capability advisories,
//! for the profile as the other sub-tabs currently hold it.

use crosshook_app::bootstrap::BootstrappedApp;
use crosshook_view_model::launch::options::steam_options::advisories;
use crosshook_view_model::launch::options::{
    CapabilityStatus, CommandArgs, EnvVarRecord, GamescopeRecord, SteamAdvisoryInputs, SteamPreview,
};
use crosshook_view_model::ServiceError;

use super::super::profile_editor::load_for_edit;

/// What the preview is built from: the profile, with the records the
/// Environment, Command Arguments, Optimizations and Gamescope tabs hold (their
/// unsaved edits included, as Classic's in-memory profile has them).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SteamPreviewRequest {
    /// Saved profile name.
    pub name: String,
    /// The Environment tab's record, when it holds one.
    pub env_vars: Option<EnvVarRecord>,
    /// The Command Arguments tab's record, when it holds one.
    pub args: Option<CommandArgs>,
    /// The Optimizations tab's enabled ids, when it holds them.
    pub option_ids: Option<Vec<String>>,
    /// The Gamescope tab's record, when it holds one.
    pub gamescope: Option<GamescopeRecord>,
}

/// The preview of `request`. Runs on the app runtime.
pub(super) async fn preview(
    app: &BootstrappedApp,
    request: SteamPreviewRequest,
) -> Result<SteamPreview, ServiceError> {
    let SteamPreviewRequest {
        name,
        env_vars,
        args,
        option_ids,
        gamescope,
    } = request;
    let profile = load_for_edit(app, name).await?;
    let launch = &profile.launch;
    let env_vars = env_vars.unwrap_or_else(|| launch.custom_env_vars.clone());
    let args = args.unwrap_or_else(|| CommandArgs {
        enabled_argument_ids: launch.command_arguments.enabled_argument_ids.clone(),
        custom_args: launch.command_arguments.custom_args.clone(),
    });
    let option_ids = &option_ids.unwrap_or_else(|| launch.optimizations.enabled_option_ids.clone());
    // The tab's record over the saved section, its unknown keys kept.
    let mut gamescope_config = launch.gamescope.clone();
    if let Some(record) = &gamescope {
        record.apply_to(&mut gamescope_config);
    }
    let services = app.services();
    let line = services.launch.steam_launch_options_command(
        option_ids,
        &env_vars,
        Some(&gamescope_config),
        &args.enabled_argument_ids,
        &args.custom_args,
    )?;
    // The advisories are a hint: a capability probe that fails shows none.
    let capabilities: Vec<CapabilityStatus> = match services.onboarding.capabilities().await {
        Ok(capabilities) => capabilities.iter().map(Into::into).collect(),
        Err(error) => {
            tracing::warn!(%error, "capabilities unavailable for the Steam options advisories");
            Vec::new()
        }
    };
    let inputs = SteamAdvisoryInputs {
        gamescope_enabled: gamescope_config.enabled,
        enabled_option_ids: option_ids.clone(),
    };
    Ok(SteamPreview {
        line,
        advisories: advisories(&inputs, &capabilities),
    })
}
