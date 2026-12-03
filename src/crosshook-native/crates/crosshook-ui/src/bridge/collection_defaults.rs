//! Collection launch defaults for the view modal's editor (YAN-800): the
//! stored defaults, a save of the editor's fields, and a member's effective
//! launch settings. The calls Classic's `collection_get_defaults`,
//! `collection_set_defaults` and the launch path's `apply_collection_defaults`
//! make; the merge itself stays in `crosshook-app`.

use crosshook_app::services::collections::LaunchDefaultsEdit;
use crosshook_app::AppError;
use crosshook_core::profile::{CollectionDefaultsSection, GameProfile};
use crosshook_view_model::library::collection_defaults::{
    DefaultsEdit, EffectiveLaunch, LaunchDefaults,
};

use crosshook_app::bootstrap::BootstrappedApp;

/// The stored defaults as the editor shows them; `None` is "nothing set".
pub(super) fn launch_defaults(section: Option<CollectionDefaultsSection>) -> LaunchDefaults {
    let Some(section) = section else {
        return LaunchDefaults::default();
    };
    let other_overrides = [
        ("optimizations", section.optimizations.is_some()),
        ("gamescope", section.gamescope.is_some()),
        ("trainer gamescope", section.trainer_gamescope.is_some()),
        ("MangoHud", section.mangohud.is_some()),
    ]
    .into_iter()
    .filter(|(_, set)| *set)
    .map(|(name, _)| name.to_owned())
    .collect();
    LaunchDefaults {
        method: section.method,
        network_isolation: section.network_isolation,
        env: section.custom_env_vars.into_iter().collect(),
        other_overrides,
    }
}

/// The editor's save as the service's edit.
pub(super) fn service_edit(edit: DefaultsEdit) -> LaunchDefaultsEdit {
    LaunchDefaultsEdit {
        method: edit.method,
        network_isolation: edit.network_isolation,
        custom_env_vars: edit.env.into_iter().collect(),
    }
}

/// The launch settings of a merged profile.
pub(super) fn effective_launch(profile: &GameProfile) -> EffectiveLaunch {
    EffectiveLaunch {
        method: profile.launch.method.clone(),
        network_isolation: profile.launch.network_isolation,
        env: profile
            .launch
            .custom_env_vars
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
    }
}

/// Loads `profile` and merges collection `collection_id`'s defaults into it
/// exactly as a launch from that collection does.
pub(super) async fn effective_profile(
    app: BootstrappedApp,
    collection_id: String,
    profile: String,
) -> Result<GameProfile, AppError> {
    let services = app.services();
    let loaded = services.profiles.load(profile).await?;
    services
        .collections
        .apply_defaults(loaded, Some(&collection_id))
        .await
}
