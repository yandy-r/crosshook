//! Conversions from `crosshook-app` / `crosshook-core` types (`app` feature).

use crosshook_app::services::health::EnrichedProfileHealthReport;
use crosshook_core::profile::{
    resolve_art_app_id, resolve_display_art_app_id, resolve_launch_method, GameProfile,
    HealthIssueSeverity, HealthStatus,
};
use crosshook_core::steam_metadata::{SteamMetadataLookupResult, SteamMetadataLookupState};

use super::detail::{
    HealthIssueLine, HealthLevel, HeroHealth, HeroProfile, OfflineReadiness, StoreMetadata,
    HEALTH_ISSUES_SHOWN,
};
use super::trainer::{
    InjectionConfig, InjectionFallback, InjectionMethod, InjectionStage, LoadedDllHook,
};
use crate::launch::LaunchMethod;
use crate::profile::editor::TrainerLoadingMode as ViewLoadingMode;

/// `first`, or `fallback` when `first` is blank.
fn non_blank(first: &str, fallback: &str) -> String {
    if first.trim().is_empty() {
        fallback.trim().to_owned()
    } else {
        first.trim().to_owned()
    }
}

impl HeroProfile {
    /// The hero summary of `profile` (as Classic's editor loads it).
    ///
    /// Prefix and Proton fall back to the Steam compatdata and Proton paths
    /// when the runtime ones are blank, so a Steam profile shows its paths
    /// (Classic's `??` only fell back on a missing section, never on blank).
    #[must_use]
    pub fn from_profile(profile: &GameProfile) -> Self {
        let method = match resolve_launch_method(profile) {
            "proton_run" => Some(LaunchMethod::ProtonRun),
            "steam_applaunch" => Some(LaunchMethod::SteamApplaunch),
            "native" => Some(LaunchMethod::Native),
            _ => None,
        };
        let shown_gamescope = profile.launch.resolved_trainer_gamescope();
        Self {
            game_name: profile.game.name.trim().to_owned(),
            art_app_id: resolve_display_art_app_id(profile).trim().to_owned(),
            has_steam_app_id: !resolve_art_app_id(profile).is_empty(),
            custom_portrait_art_path: profile.game.custom_portrait_art_path.trim().to_owned(),
            method,
            game_path: profile.game.executable_path.trim().to_owned(),
            trainer_path: profile.trainer.path.trim().to_owned(),
            prefix_path: non_blank(&profile.runtime.prefix_path, &profile.steam.compatdata_path),
            proton_path: non_blank(&profile.runtime.proton_path, &profile.steam.proton_path),
            pre_launch_hooks: profile.pre_launch_hooks.len(),
            post_exit_hooks: profile.post_exit_hooks.len(),
            launch_optimizations: profile.launch.optimizations.enabled_option_ids.clone(),
            network_isolation: profile.launch.network_isolation,
            trainer_type: match profile.trainer.trainer_type.trim() {
                "" => "unknown".to_owned(),
                id => id.to_owned(),
            },
            trainer_loading_mode: match profile.trainer.loading_mode {
                crosshook_core::profile::TrainerLoadingMode::SourceDirectory => {
                    ViewLoadingMode::SourceDirectory
                }
                crosshook_core::profile::TrainerLoadingMode::CopyToPrefix => {
                    ViewLoadingMode::CopyToPrefix
                }
            },
            trainer_gamescope_enabled: shown_gamescope.enabled,
            trainer_gamescope_from_game: !profile.launch.trainer_gamescope.enabled
                && profile.launch.gamescope.enabled,
            injection: InjectionConfig {
                loaded_hooks: profile
                    .injection
                    .loaded_hooks
                    .iter()
                    .map(|hook| LoadedDllHook {
                        id: hook.id.clone(),
                        name: hook.name.clone(),
                        path: hook.path.clone(),
                        enabled: hook.enabled,
                    })
                    .collect(),
                method: match profile.injection.method {
                    crosshook_core::profile::InjectionMethod::Disabled => InjectionMethod::Disabled,
                    crosshook_core::profile::InjectionMethod::LoadLibrary => {
                        InjectionMethod::LoadLibrary
                    }
                    crosshook_core::profile::InjectionMethod::ManualMap => {
                        InjectionMethod::ManualMap
                    }
                },
                stage: match profile.injection.stage {
                    crosshook_core::profile::InjectionStage::TrainerLaunch => {
                        InjectionStage::TrainerLaunch
                    }
                    crosshook_core::profile::InjectionStage::GameProcessReady => {
                        InjectionStage::GameProcessReady
                    }
                    crosshook_core::profile::InjectionStage::Manual => InjectionStage::Manual,
                },
                timeout_ms: profile.injection.timeout_ms,
                fallback: match profile.injection.fallback {
                    crosshook_core::profile::InjectionFallback::WarnAndContinue => {
                        InjectionFallback::WarnAndContinue
                    }
                    crosshook_core::profile::InjectionFallback::DisableHook => {
                        InjectionFallback::DisableHook
                    }
                    crosshook_core::profile::InjectionFallback::AbortLaunch => {
                        InjectionFallback::AbortLaunch
                    }
                },
            },
        }
    }
}

impl From<&EnrichedProfileHealthReport> for HeroHealth {
    fn from(report: &EnrichedProfileHealthReport) -> Self {
        let core = &report.core;
        Self {
            level: match core.status {
                HealthStatus::Healthy => HealthLevel::Healthy,
                HealthStatus::Stale => HealthLevel::Stale,
                HealthStatus::Broken => HealthLevel::Broken,
            },
            launch_method: core.launch_method.clone(),
            checked_at: core.checked_at.clone(),
            issues: core
                .issues
                .iter()
                .take(HEALTH_ISSUES_SHOWN)
                .map(|issue| HealthIssueLine {
                    severity: match issue.severity {
                        HealthIssueSeverity::Error => "error",
                        HealthIssueSeverity::Warning => "warning",
                        HealthIssueSeverity::Info => "info",
                    }
                    .to_owned(),
                    message: issue.message.clone(),
                })
                .collect(),
            offline: report
                .offline_readiness
                .as_ref()
                .map(|brief| OfflineReadiness {
                    score: brief.score,
                    state: brief.readiness_state.clone(),
                    checked_at: brief.checked_at.clone(),
                    blocking_reasons: brief.blocking_reasons.clone(),
                }),
        }
    }
}

impl From<&SteamMetadataLookupResult> for StoreMetadata {
    fn from(result: &SteamMetadataLookupResult) -> Self {
        let available = matches!(
            result.state,
            SteamMetadataLookupState::Ready | SteamMetadataLookupState::Stale
        ) && result.app_details.is_some();
        let details = result.app_details.as_ref().filter(|_| available);
        let text =
            |value: Option<&String>| value.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
        Self {
            available,
            stale: available && result.is_stale,
            name: details.and_then(|d| text(d.name.as_ref())),
            description: details.and_then(|d| text(d.short_description.as_ref())),
            genres: details
                .map(|d| {
                    d.genres
                        .iter()
                        .map(|g| g.description.trim().to_owned())
                        .filter(|g| !g.is_empty())
                        .collect()
                })
                .unwrap_or_default(),
        }
    }
}

#[cfg(test)]
mod tests;
