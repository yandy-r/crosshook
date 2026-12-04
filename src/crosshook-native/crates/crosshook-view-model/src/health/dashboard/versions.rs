//! "Check All Versions": every displayed profile's version status, one at a time.

use std::sync::Arc;

use super::{HealthDashboard, HealthEffect, VersionScan};
use crate::health::model::{Metadata, Report, StartupVersionScan};
use crate::ServiceError;

impl HealthDashboard {
    /// The startup version scan, once read; `None` before (or when the read failed).
    pub fn startup_version_scan(&self) -> Option<StartupVersionScan> {
        self.startup_versions
    }

    /// The startup report's version scan was read. A failed read keeps what is shown.
    pub(super) fn startup_versions_loaded(
        &mut self,
        result: Result<StartupVersionScan, ServiceError>,
    ) {
        let Ok(scan) = result else {
            return;
        };
        // Reads can answer out of order: a finished scan never goes back to running.
        let finished = |scan: &StartupVersionScan| {
            !matches!(
                scan,
                StartupVersionScan::Pending | StartupVersionScan::Running
            )
        };
        if self.startup_versions.as_ref().is_some_and(finished) && !finished(&scan) {
            return;
        }
        self.startup_versions = Some(scan);
    }

    /// The version scan's `(done, total)`, while it runs.
    pub fn version_progress(&self) -> Option<(usize, usize)> {
        self.version_scan
            .as_ref()
            .map(|scan| (scan.done, scan.total))
    }

    /// Classic `handleCheckAllVersions`: every displayed profile, in display order, one
    /// at a time; then a batch so the Version column shows the results.
    pub(super) fn check_versions(&mut self) -> Vec<HealthEffect> {
        if self.version_scan.is_some() || self.visible.is_empty() {
            return Vec::new();
        }
        let mut queue: std::collections::VecDeque<String> = self
            .visible
            .iter()
            .filter_map(|&index| self.rows.get(index).map(|report| report.name.clone()))
            .collect();
        let total = queue.len();
        let first = queue.pop_front();
        self.version_statuses.clear();
        self.version_scan = Some(VersionScan {
            done: 0,
            total,
            queue,
            stale: false,
        });
        first
            .map(|name| HealthEffect::CheckVersion { name })
            .into_iter()
            .collect()
    }

    /// One check finished (errors are ignored, as in Classic): its status is kept, then
    /// the next check runs, or the batch.
    pub(super) fn version_checked(
        &mut self,
        name: String,
        status: Option<String>,
    ) -> Vec<HealthEffect> {
        let Some(scan) = self.version_scan.as_mut() else {
            return Vec::new();
        };
        // The stale mark covers only the check that was in flight, failed or not.
        let stale = std::mem::take(&mut scan.stale);
        if let Some(status) = status.filter(|_| !stale) {
            self.version_statuses.insert(name, status);
        }
        scan.done += 1;
        if let Some(name) = scan.queue.pop_front() {
            return vec![HealthEffect::CheckVersion { name }];
        }
        self.version_scan = None;
        if self.loading {
            self.trailing = true;
            return Vec::new();
        }
        vec![self.start_batch(true)]
    }

    /// `report` with the status the last version scan computed for it, if any.
    pub(super) fn overlay_version(&self, report: Arc<Report>) -> Arc<Report> {
        let Some(status) = self.version_statuses.get(&report.name) else {
            return report;
        };
        let Some(metadata) = report.metadata.as_ref() else {
            return report;
        };
        if metadata.version_status.as_deref() == Some(status.as_str()) {
            return report;
        }
        Arc::new(Report {
            metadata: Some(Metadata {
                version_status: Some(status.clone()),
                ..metadata.clone()
            }),
            ..(*report).clone()
        })
    }
}
