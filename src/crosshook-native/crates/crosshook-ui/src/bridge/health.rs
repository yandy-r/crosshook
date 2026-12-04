//! Health dashboard effects (M4-04, YAN-783): batch and single validation, the
//! cached snapshots and the startup batch, through `crosshook_app::services::health`
//! (the calls Classic's `batch_validate_profiles`, `get_profile_health` and
//! `get_cached_health_snapshots` commands make).
//!
//! The batch is the app's supervised `health-batch` job; nothing here scans on the
//! UI thread. Results arrive as intents; the page's app-event subscription maps
//! the startup batch's finished event and profile changes ([`health_intent`]).

use std::rc::Rc;

use crosshook_app::bootstrap::{BootstrappedApp, JobState};
use crosshook_app::AppError;
use crosshook_view_model::health::offline::{
    HashCheck, OfflineReport, TrainerCatalog, TrainerType,
};
use crosshook_view_model::health::{
    CachedSnapshot, HealthDashboard, HealthEffect, HealthIntent, Report, StartupHealth,
    StartupVersionScan, Summary,
};
use crosshook_view_model::{ServiceError, ServiceErrorKind};

use super::call::LocalFuture;
use super::effects::EffectRunner;
use super::events::{app_events, UiEvent};
use super::session::run_on;
use super::startup_report::StartupJob;
use super::Session;

/// The health services the dashboard calls.
pub trait HealthPort: 'static {
    /// Validates and enriches every profile (a `health-batch` job).
    fn batch(&self) -> LocalFuture<Result<Summary, ServiceError>>;
    /// Validates one profile.
    fn single(&self, name: String) -> LocalFuture<Result<Report, ServiceError>>;
    /// The snapshots kept by the last batch. `Unavailable` when the metadata store is off.
    fn cached(&self) -> LocalFuture<Result<Vec<CachedSnapshot>, ServiceError>>;
    /// The startup health batch, as the startup report holds it.
    fn startup(&self) -> LocalFuture<Result<StartupHealth, ServiceError>>;
    /// The startup version scan, as the startup report holds it.
    fn startup_version_scan(&self) -> LocalFuture<Result<StartupVersionScan, ServiceError>>;
    /// The favorite profile names (metadata only).
    fn favorites(&self) -> LocalFuture<Result<Vec<String>, ServiceError>>;
    /// Checks one profile's version status (Classic `check_version_status`) and returns
    /// it (`game_updated`, …). The service does not store it.
    fn check_version(&self, name: String) -> LocalFuture<Result<String, ServiceError>>;
    /// The cached offline readiness snapshots (Classic
    /// `get_cached_offline_readiness_snapshots`).
    fn offline_cached(&self) -> LocalFuture<Result<Vec<OfflineReport>, ServiceError>>;
    /// Whether the startup offline-readiness job has ended (any outcome).
    fn startup_offline(&self) -> LocalFuture<Result<bool, ServiceError>>;
    /// Scores every profile's offline readiness (Classic `batch_offline_readiness`).
    fn offline_scan(&self) -> LocalFuture<Result<Vec<OfflineReport>, ServiceError>>;
    /// The trainer type catalog.
    fn trainer_types(&self) -> LocalFuture<Result<TrainerCatalog, ServiceError>>;
    /// Verifies a profile's trainer file hash (Classic `verify_trainer_hash`).
    fn verify_hash(&self, name: String) -> LocalFuture<Result<HashCheck, ServiceError>>;
}

/// The production port over the bootstrapped app.
#[derive(Clone)]
pub struct AppHealth {
    app: BootstrappedApp,
}

impl AppHealth {
    /// A port over the session's app.
    pub fn new(session: &Session) -> Self {
        Self {
            app: session.app().clone(),
        }
    }

    fn run<T: Send + 'static>(
        &self,
        work: impl std::future::Future<Output = Result<T, AppError>> + Send + 'static,
    ) -> LocalFuture<Result<T, ServiceError>> {
        let spawned = run_on(&self.app, work);
        Box::pin(async move { Ok(spawned.await??) })
    }
}

impl HealthPort for AppHealth {
    fn offline_cached(&self) -> LocalFuture<Result<Vec<OfflineReport>, ServiceError>> {
        let health = self.app.services().health.clone();
        self.run(async move {
            let rows = health.cached_offline_readiness_snapshots().await?;
            Ok(rows.iter().map(OfflineReport::from).collect())
        })
    }

    fn startup_offline(&self) -> LocalFuture<Result<bool, ServiceError>> {
        let app = self.app.clone();
        self.run(async move {
            Ok(!matches!(
                app.startup_report().jobs.offline_readiness,
                JobState::Pending | JobState::Running
            ))
        })
    }

    fn offline_scan(&self) -> LocalFuture<Result<Vec<OfflineReport>, ServiceError>> {
        let offline = self.app.services().offline.clone();
        self.run(async move {
            let reports = offline.batch_readiness().await?;
            Ok(reports.iter().map(OfflineReport::from).collect())
        })
    }

    fn trainer_types(&self) -> LocalFuture<Result<TrainerCatalog, ServiceError>> {
        let offline = self.app.services().offline.clone();
        self.run(async move {
            Ok(TrainerCatalog {
                types: offline
                    .trainer_type_catalog()
                    .iter()
                    .map(TrainerType::from)
                    .collect(),
                // Reads the OS release file: off the UI thread with the catalog.
                steam_deck: crosshook_core::platform::is_steam_deck(),
            })
        })
    }

    fn verify_hash(&self, name: String) -> LocalFuture<Result<HashCheck, ServiceError>> {
        let offline = self.app.services().offline.clone();
        self.run(async move { Ok(HashCheck::from(&offline.verify_trainer_hash(name).await?)) })
    }

    fn check_version(&self, name: String) -> LocalFuture<Result<String, ServiceError>> {
        let version = self.app.services().version.clone();
        self.run(async move {
            let result = version.check_status(name).await?;
            Ok(result.status.as_str().to_owned())
        })
    }

    fn startup_version_scan(&self) -> LocalFuture<Result<StartupVersionScan, ServiceError>> {
        let app = self.app.clone();
        self.run(async move {
            Ok(match &app.startup_report().jobs.version_scan {
                JobState::Pending => StartupVersionScan::Pending,
                JobState::Running => StartupVersionScan::Running,
                JobState::Complete { data } => StartupVersionScan::Complete {
                    scanned: data.scanned,
                    mismatches: data.mismatches,
                },
                JobState::Failed { .. } => StartupVersionScan::Unavailable,
                JobState::Skipped { .. } => StartupVersionScan::Skipped,
            })
        })
    }

    fn favorites(&self) -> LocalFuture<Result<Vec<String>, ServiceError>> {
        let profiles = self.app.services().profiles.clone();
        self.run(async move { profiles.list_favorites().await })
    }

    fn batch(&self) -> LocalFuture<Result<Summary, ServiceError>> {
        let health = self.app.services().health.clone();
        self.run(async move { Ok(Summary::from(&health.batch_summary().await?)) })
    }

    fn single(&self, name: String) -> LocalFuture<Result<Report, ServiceError>> {
        let health = self.app.services().health.clone();
        self.run(async move { Ok(Report::from(&health.profile_health(name).await?)) })
    }

    fn cached(&self) -> LocalFuture<Result<Vec<CachedSnapshot>, ServiceError>> {
        let health = self.app.services().health.clone();
        let app = self.app.clone();
        // The service answers an empty list when the store is off; the page needs to
        // know, to show its degraded banner.
        let work = self.run(async move {
            if !app.stores().metadata.is_available() {
                return Ok(None);
            }
            // The previous session's snapshots, read before the startup batch replaced them.
            let rows = health.session_snapshots().await?;
            Ok(Some(rows.iter().map(CachedSnapshot::from).collect()))
        });
        Box::pin(async move {
            work.await?.ok_or_else(|| {
                ServiceError::new(ServiceErrorKind::Unavailable, "metadata store unavailable")
            })
        })
    }

    fn startup(&self) -> LocalFuture<Result<StartupHealth, ServiceError>> {
        let app = self.app.clone();
        self.run(async move {
            Ok(match &app.startup_report().jobs.health {
                JobState::Pending | JobState::Running => StartupHealth::Pending,
                JobState::Complete { data } => StartupHealth::Complete(Summary::from(&**data)),
                JobState::Failed { .. } | JobState::Skipped { .. } => StartupHealth::Unavailable,
            })
        })
    }
}

/// Runs health effects through a port.
pub struct HealthEffects<P: ?Sized> {
    port: Rc<P>,
}

impl<P: HealthPort + ?Sized> HealthEffects<P> {
    /// Wraps `port`.
    pub fn new(port: Rc<P>) -> Self {
        Self { port }
    }
}

impl<P: HealthPort + ?Sized> EffectRunner<HealthDashboard> for HealthEffects<P> {
    fn run(&self, effect: HealthEffect) -> LocalFuture<Option<HealthIntent>> {
        let port = self.port.clone();
        match effect {
            HealthEffect::LoadCached => {
                Box::pin(async move { Some(HealthIntent::CachedLoaded(port.cached().await)) })
            }
            HealthEffect::LoadStartup => {
                Box::pin(async move { Some(HealthIntent::StartupLoaded(port.startup().await)) })
            }
            HealthEffect::Batch { seq } => Box::pin(async move {
                let result = port.batch().await;
                Some(HealthIntent::BatchLoaded { seq, result })
            }),
            HealthEffect::CheckVersion { name } => Box::pin(async move {
                // Errors are ignored, as in Classic: the scan moves to the next profile.
                let status = match port.check_version(name.clone()).await {
                    Ok(status) => Some(status),
                    Err(error) => {
                        tracing::debug!(%error, "version check failed");
                        None
                    }
                };
                Some(HealthIntent::VersionChecked { name, status })
            }),
            HealthEffect::LoadOfflineCached => Box::pin(async move {
                Some(HealthIntent::OfflineCachedLoaded(
                    port.offline_cached().await,
                ))
            }),
            HealthEffect::LoadStartupOffline => Box::pin(async move {
                Some(HealthIntent::StartupOfflineLoaded(
                    port.startup_offline().await,
                ))
            }),
            HealthEffect::ScanOffline => {
                Box::pin(
                    async move { Some(HealthIntent::OfflineScanned(port.offline_scan().await)) },
                )
            }
            HealthEffect::LoadTrainerTypes => Box::pin(async move {
                Some(HealthIntent::TrainerTypesLoaded(port.trainer_types().await))
            }),
            HealthEffect::VerifyHash { name } => Box::pin(async move {
                let result = port.verify_hash(name.clone()).await;
                Some(HealthIntent::HashVerified { name, result })
            }),
            HealthEffect::LoadStartupVersionScan => Box::pin(async move {
                Some(HealthIntent::StartupVersionScanLoaded(
                    port.startup_version_scan().await,
                ))
            }),
            HealthEffect::LoadFavorites => {
                Box::pin(async move { Some(HealthIntent::FavoritesLoaded(port.favorites().await)) })
            }
            HealthEffect::Single { name, epoch } => Box::pin(async move {
                let result = port.single(name.clone()).await.map(Box::new);
                Some(HealthIntent::SingleLoaded {
                    name,
                    epoch,
                    result,
                })
            }),
        }
    }
}

/// The dashboard intent an app event asks for, if any. A bus lag refetches, the
/// startup batch's finish re-reads the startup report, and a profile change (never a
/// favorite-only one, which re-reads the favorites instead) or a game exit re-validates in
/// the background, and the startup version scan's finish re-reads its result and
/// re-validates (new version status).
pub fn health_intent(event: &UiEvent) -> Option<HealthIntent> {
    match event {
        UiEvent::Resync => Some(HealthIntent::Mount),
        UiEvent::ProfilesChanged {
            favorite_only: true,
            ..
        } => Some(HealthIntent::FavoritesChanged),
        UiEvent::StartupJobFinished(StartupJob::Health) => Some(HealthIntent::StartupFinished),
        UiEvent::StartupJobFinished(StartupJob::OfflineReadiness) => {
            Some(HealthIntent::StartupOfflineFinished)
        }
        UiEvent::StartupJobFinished(StartupJob::VersionScan) => {
            Some(HealthIntent::StartupVersionScanFinished)
        }
        UiEvent::ProfilesChanged {
            favorite_only: false,
            ..
        }
        | UiEvent::GameExited { .. } => Some(HealthIntent::ProfilesChanged),
        _ => None,
    }
}

/// The production host: effects through [`AppHealth`] and one app-event subscription.
pub fn health_host(session: &Session) -> crate::screens::health::HealthHost {
    let events = session.clone();
    crate::screens::health::HealthHost {
        runner: Rc::new(HealthEffects::new(Rc::new(AppHealth::new(session)))),
        events: Rc::new(move |cx| {
            app_events(&events, cx, |screen, event, cx| {
                if let Some(intent) = health_intent(&event) {
                    screen.send(intent, cx);
                }
            })
        }),
        clipboard: Rc::new(crate::platform::clipboard::SystemClipboard),
        links: super::external_links(session),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_events_map_to_dashboard_intents() {
        assert_eq!(health_intent(&UiEvent::Resync), Some(HealthIntent::Mount));
        assert_eq!(
            health_intent(&UiEvent::StartupJobFinished(StartupJob::Health)),
            Some(HealthIntent::StartupFinished)
        );
        assert_eq!(
            health_intent(&UiEvent::StartupJobFinished(StartupJob::VersionScan)),
            Some(HealthIntent::StartupVersionScanFinished)
        );
        assert_eq!(
            health_intent(&UiEvent::StartupJobFinished(StartupJob::UmuRefresh)),
            None
        );
        assert_eq!(
            health_intent(&UiEvent::ProfilesChanged {
                names: vec!["a".into()],
                favorite_only: false,
            }),
            Some(HealthIntent::ProfilesChanged)
        );
        assert_eq!(
            health_intent(&UiEvent::ProfilesChanged {
                names: vec!["a".into()],
                favorite_only: true,
            }),
            Some(HealthIntent::FavoritesChanged)
        );
    }
}
