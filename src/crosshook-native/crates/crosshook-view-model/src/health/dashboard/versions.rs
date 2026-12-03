//! "Check All Versions": every displayed profile's version status, one at a time.

use super::{HealthDashboard, HealthEffect, VersionScan};

impl HealthDashboard {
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
        self.version_scan = Some(VersionScan {
            done: 0,
            total,
            queue,
        });
        first
            .map(|name| HealthEffect::CheckVersion { name })
            .into_iter()
            .collect()
    }

    /// One check finished (errors are ignored, as in Classic): the next one, or the batch.
    pub(super) fn version_checked(&mut self, _name: &str) -> Vec<HealthEffect> {
        let Some(scan) = self.version_scan.as_mut() else {
            return Vec::new();
        };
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
}
