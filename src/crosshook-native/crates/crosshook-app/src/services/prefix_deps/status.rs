//! Read-only status queries: the repair status of a prefix and the cached
//! dependency states of a profile.

use crosshook_core::metadata::PrefixDependencyStateRow;
use crosshook_core::prefix_deps::{DependencyState, PrefixDependencyStatus};

use super::{PrefixDepsService, PrefixVersionRepairStatus};
use crate::jobs::JobKey;
use crate::services::process::prefix_job_key;
use crate::services::run_blocking;
use crate::AppError;
use tokio::sync::broadcast;

/// Wake-on-event subscription for the canonical prefix's job lock.
pub struct PrefixActivity {
    key: JobKey,
    changes: broadcast::Receiver<JobKey>,
}

impl PrefixActivity {
    /// Waits for a lock change. A lagged receiver also requests a fresh snapshot.
    pub async fn changed(&mut self) -> Option<()> {
        loop {
            match self.changes.recv().await {
                Ok(key) if key == self.key => return Some(()),
                Ok(_) => {}
                Err(broadcast::error::RecvError::Lagged(_)) => return Some(()),
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    }
}

impl PrefixDepsService {
    /// Watches jobs sharing the physical prefix, including installs through another view.
    ///
    /// # Errors
    /// The same path validation as [Self::repair_status].
    pub async fn watch_activity(&self, prefix_path: String) -> Result<PrefixActivity, AppError> {
        let changes = self.jobs.key_changes();
        let (_, key) = run_blocking(move || prefix_job_key(&prefix_path)).await?;
        Ok(PrefixActivity { key, changes })
    }

    /// The Windows-version repair status of `prefix_path`.
    ///
    /// The raw path is normalized to its canonical `pfx`, so aliases share one
    /// status (I5). `in_progress` reports whether a job (install, repair or
    /// recovery) holds the prefix right now; `last_recovery` is the last
    /// automatic recovery of the prefix in this session.
    ///
    /// # Errors
    /// `Validation { field: "prefix_path" }` for a missing prefix or a corrupt
    /// row, and the store's load error.
    pub async fn repair_status(
        &self,
        prefix_path: String,
    ) -> Result<PrefixVersionRepairStatus, AppError> {
        self.repair_status_for(prefix_path, None).await
    }

    /// [`Self::repair_status`] for profile `requesting_profile`:
    /// `repair_proton` names the build [`Self::repair_for`] from that profile
    /// would run a winetricks row with, and `dependency_tool` the tool a
    /// check or install from it runs with.
    ///
    /// # Errors
    /// See [`Self::repair_status`].
    pub async fn repair_status_for(
        &self,
        prefix_path: String,
        requesting_profile: Option<String>,
    ) -> Result<PrefixVersionRepairStatus, AppError> {
        let service = self.clone();
        let requester = requesting_profile.filter(|name| !name.trim().is_empty());
        run_blocking(move || {
            let (canonical, key) = prefix_job_key(&prefix_path)?;
            // A held prefix's row is provisional and no UI offers a repair
            // then, so the Proton build (host file tests) is not resolved.
            let in_progress = service.jobs.is_key_held(&key);
            let mut status =
                service
                    .journal
                    .status_for(&canonical, requester.as_deref(), !in_progress)?;
            status.in_progress = in_progress;
            status.last_recovery = service.recoveries.get(&canonical);
            status.dependency_tool = requester
                .as_deref()
                .and_then(|profile| service.dependency_tool_status(profile, &prefix_path));
            Ok(status)
        })
        .await
    }

    /// The cached dependency states of `profile_name` for `prefix_path` (the
    /// raw path the states were recorded with). An unindexed profile is
    /// looked up under its name, as before.
    ///
    /// # Errors
    /// The metadata store's load error.
    pub async fn dependency_status(
        &self,
        profile_name: String,
        prefix_path: String,
    ) -> Result<Vec<PrefixDependencyStatus>, AppError> {
        let metadata = self.metadata.clone();
        run_blocking(move || {
            let profile_id = metadata
                .lookup_profile_id(&profile_name)
                .ok()
                .flatten()
                .unwrap_or(profile_name);
            Ok(metadata
                .load_prefix_dep_states(&profile_id)?
                .into_iter()
                .filter(|row| row.prefix_path == prefix_path)
                .map(dependency_status_from_row)
                .collect())
        })
        .await
    }
}

fn dependency_status_from_row(row: PrefixDependencyStateRow) -> PrefixDependencyStatus {
    PrefixDependencyStatus {
        package_name: row.package_name,
        state: match row.state.as_str() {
            "installed" => DependencyState::Installed,
            "missing" => DependencyState::Missing,
            "install_failed" => DependencyState::InstallFailed,
            "check_failed" => DependencyState::CheckFailed,
            "user_skipped" => DependencyState::UserSkipped,
            _ => DependencyState::Unknown,
        },
        checked_at: row.checked_at,
        installed_at: row.installed_at,
        last_error: row.last_error,
    }
}
