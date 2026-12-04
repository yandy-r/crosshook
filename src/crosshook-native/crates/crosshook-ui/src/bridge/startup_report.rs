//! The startup report, as views see it.
//!
//! The app records startup results in a live report instead of emitting
//! events after a delay. A view reads it once on mount
//! ([`Session::startup_snapshot`]) and re-reads it whenever
//! [`super::UiEvent::refreshes_startup_report`] says so. Only the fields a
//! native screen consumes today are copied; screens add theirs as they land.

use std::future::Future;

use crosshook_app::bootstrap::{JobState, StartupJobs, StartupReport};
use crosshook_app::StartupJobKind;
use crosshook_view_model::ServiceError;

use super::Session;

/// A startup task whose result the report retains.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StartupJob {
    /// Profile health batch.
    Health,
    /// Offline readiness scan.
    OfflineReadiness,
    /// Steam/trainer version correlation scan.
    VersionScan,
    /// umu database refresh.
    UmuRefresh,
    /// Flatpak background portal request.
    BackgroundPortal,
}

impl From<StartupJobKind> for StartupJob {
    fn from(kind: StartupJobKind) -> Self {
        match kind {
            StartupJobKind::HealthBatch => Self::Health,
            StartupJobKind::OfflineReadiness => Self::OfflineReadiness,
            StartupJobKind::VersionScan => Self::VersionScan,
            StartupJobKind::UmuRefresh => Self::UmuRefresh,
            StartupJobKind::BackgroundPortal => Self::BackgroundPortal,
        }
    }
}

/// Where a startup job is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartupPhase {
    /// Not started.
    Pending,
    /// Running.
    Running,
    /// Finished; its data is in the report.
    Complete,
    /// Failed with a sanitized message.
    Failed(String),
    /// Not run, with the reason.
    Skipped(String),
}

impl<T> From<&JobState<T>> for StartupPhase {
    fn from(state: &JobState<T>) -> Self {
        match state {
            JobState::Pending => Self::Pending,
            JobState::Running => Self::Running,
            JobState::Complete { .. } => Self::Complete,
            JobState::Failed { message } => Self::Failed(message.clone()),
            JobState::Skipped { reason } => Self::Skipped(reason.clone()),
        }
    }
}

/// Whether the first-run wizard should offer itself (`StartupReport::onboarding`,
/// recomputed from settings and the profile list on every read).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OnboardingPrompt {
    /// Onboarding has not been dismissed (`onboarding_completed` is unset).
    pub show: bool,
    /// At least one profile exists.
    pub has_profiles: bool,
}

impl OnboardingPrompt {
    /// Whether to open the wizard on start: not dismissed and no profile yet
    /// (Classic `AppShell.tsx`).
    pub fn should_open(&self) -> bool {
        self.show && !self.has_profiles
    }
}

/// What the native UI reads from the startup report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartupSnapshot {
    /// Profile to open on mount, when settings and the store agree.
    pub auto_load_profile: Option<String>,
    /// Every startup job and its phase, in [`StartupJob`] order.
    pub jobs: Vec<(StartupJob, StartupPhase)>,
    /// Neither the instance lock nor the session-bus name guards this
    /// process, so a second CrossHook could start beside it (YAN-1939).
    pub instance_unguarded: bool,
    /// Whether the onboarding wizard is due.
    pub onboarding: OnboardingPrompt,
}

impl StartupSnapshot {
    /// The phase of `job`.
    pub fn phase(&self, job: StartupJob) -> Option<&StartupPhase> {
        self.jobs
            .iter()
            .find(|(candidate, _)| *candidate == job)
            .map(|(_, phase)| phase)
    }
}

impl From<&StartupReport> for StartupSnapshot {
    fn from(report: &StartupReport) -> Self {
        Self {
            auto_load_profile: report.auto_load_profile.clone(),
            jobs: job_phases(&report.jobs),
            instance_unguarded: report.degraded.instance_unguarded,
            onboarding: OnboardingPrompt {
                show: report.onboarding.show,
                has_profiles: report.onboarding.has_profiles,
            },
        }
    }
}

fn job_phases(jobs: &StartupJobs) -> Vec<(StartupJob, StartupPhase)> {
    vec![
        (StartupJob::Health, (&jobs.health).into()),
        (
            StartupJob::OfflineReadiness,
            (&jobs.offline_readiness).into(),
        ),
        (StartupJob::VersionScan, (&jobs.version_scan).into()),
        (StartupJob::UmuRefresh, (&jobs.umu_refresh).into()),
        (
            StartupJob::BackgroundPortal,
            (&jobs.background_portal).into(),
        ),
    ]
}

impl Session {
    /// Reads a fresh startup report on the app runtime.
    pub fn startup_snapshot(
        &self,
    ) -> impl Future<Output = Result<StartupSnapshot, ServiceError>> + 'static {
        let app = self.app().clone();
        self.run(async move { StartupSnapshot::from(&app.startup_report()) })
    }
}

/// Counts only. File and directory names never reach the notification.
pub(crate) struct MigrationCounts {
    pub config: usize,
    pub imported: usize,
    pub skipped: usize,
}

pub(crate) struct StartupNotices {
    pub migration: Option<MigrationCounts>,
    pub newer_schema: Option<(u32, u32)>,
    pub background: crosshook_view_model::settings::runtime_services::BackgroundProtection,
    pub version_mismatches: u32,
}

impl StartupNotices {
    pub(super) fn from_report(
        report: StartupReport,
        holder: crosshook_app::services::background::BackgroundProtectionState,
    ) -> Self {
        Self {
            migration: report.flatpak.migration.map(|migration| MigrationCounts {
                config: usize::from(migration.imported_config),
                imported: migration.imported_subtrees.len(),
                skipped: migration.skipped_subtrees.len(),
            }),
            newer_schema: match report.degraded.metadata {
                crosshook_core::metadata::MetadataStatus::NewerSchema { found, supported } => {
                    Some((found, supported))
                }
                _ => None,
            },
            background: super::nags::background_protection(holder, &report.jobs.background_portal),
            version_mismatches: match report.jobs.version_scan {
                JobState::Complete { data } => data.mismatches,
                _ => 0,
            },
        }
    }
}

impl Session {
    pub(crate) fn startup_notices(
        &self,
    ) -> impl Future<Output = Result<StartupNotices, ServiceError>> + 'static {
        let app = self.app().clone();
        self.run(async move {
            let report = app.startup_report();
            let (holder, _) = app.services().background.status();
            StartupNotices::from_report(report, holder)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn job_states_map_to_phases() {
        assert_eq!(
            StartupPhase::from(&JobState::<()>::Pending),
            StartupPhase::Pending
        );
        assert_eq!(
            StartupPhase::from(&JobState::Complete { data: 3 }),
            StartupPhase::Complete
        );
        assert_eq!(
            StartupPhase::from(&JobState::<()>::Skipped {
                reason: "bench".into()
            }),
            StartupPhase::Skipped("bench".into())
        );
    }

    fn report(instance_unguarded: bool, show: bool, has_profiles: bool) -> StartupReport {
        use crosshook_app::bootstrap::{
            DegradedStores, FlatpakMode, FlatpakStartup, OnboardingStartup, StartupJobs as AppJobs,
        };
        use crosshook_core::metadata::MetadataStatus;

        StartupReport {
            auto_load_profile: None,
            start_route: None,
            onboarding: OnboardingStartup { show, has_profiles },
            flatpak: FlatpakStartup {
                mode: FlatpakMode::Native,
                migration: None,
            },
            degraded: DegradedStores {
                metadata: MetadataStatus::Ok,
                metadata_error: None,
                settings_unreadable: false,
                logging_unavailable: false,
                instance_unguarded,
            },
            jobs: AppJobs {
                health: JobState::Pending,
                offline_readiness: JobState::Pending,
                version_scan: JobState::Pending,
                umu_refresh: JobState::Pending,
                background_portal: JobState::Pending,
            },
        }
    }

    #[test]
    fn startup_notice_projects_the_report_without_migration_paths() {
        use crosshook_app::bootstrap::{FlatpakMigrationReport, VersionScanSummary};
        use crosshook_app::services::background::BackgroundProtectionState;
        use crosshook_core::metadata::MetadataStatus;

        let mut report = report(false, false, true);
        report.flatpak.migration = Some(FlatpakMigrationReport {
            imported_config: true,
            imported_subtrees: vec!["profiles".into(), "data".into()],
            skipped_subtrees: vec!["logs".into()],
            error: None,
        });
        report.degraded.metadata = MetadataStatus::NewerSchema {
            found: 30,
            supported: 29,
        };
        report.jobs.version_scan = JobState::Complete {
            data: VersionScanSummary {
                scanned: 5,
                mismatches: 3,
            },
        };
        let notices = StartupNotices::from_report(report, BackgroundProtectionState::Available);
        let counts = notices.migration.expect("migration counts");
        assert_eq!((counts.config, counts.imported, counts.skipped), (1, 2, 1));
        assert_eq!(notices.newer_schema, Some((30, 29)));
        assert_eq!(notices.version_mismatches, 3);
    }

    #[test]
    fn snapshot_keeps_the_instance_unguarded_flag() {
        for unguarded in [true, false] {
            let snapshot = StartupSnapshot::from(&report(unguarded, false, false));
            assert_eq!(snapshot.instance_unguarded, unguarded);
        }
    }

    #[test]
    fn the_snapshot_projects_the_onboarding_prompt() {
        for (show, has_profiles, opens) in [
            (true, false, true),
            (true, true, false),
            (false, false, false),
            (false, true, false),
        ] {
            let prompt = StartupSnapshot::from(&report(false, show, has_profiles)).onboarding;
            assert_eq!(prompt, OnboardingPrompt { show, has_profiles });
            assert_eq!(prompt.should_open(), opens);
        }
    }

    #[test]
    fn every_startup_job_kind_has_a_ui_job() {
        for kind in [
            StartupJobKind::HealthBatch,
            StartupJobKind::OfflineReadiness,
            StartupJobKind::VersionScan,
            StartupJobKind::UmuRefresh,
            StartupJobKind::BackgroundPortal,
        ] {
            let job = StartupJob::from(kind);
            let snapshot = StartupSnapshot {
                auto_load_profile: None,
                jobs: vec![(job, StartupPhase::Running)],
                instance_unguarded: false,
                onboarding: OnboardingPrompt {
                    show: false,
                    has_profiles: false,
                },
            };
            assert_eq!(snapshot.phase(job), Some(&StartupPhase::Running));
        }
    }
}
