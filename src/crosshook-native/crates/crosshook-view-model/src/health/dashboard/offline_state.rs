//! Offline readiness state (Classic `useOfflineReadiness`): the cached snapshots paint
//! first, and one live scan per page starts when the startup readiness job has ended.

use std::collections::HashMap;
use std::sync::Arc;

use super::{HealthDashboard, HealthEffect};
use crate::health::offline::OfflineReport;
use crate::ServiceError;

impl HealthDashboard {
    /// Offline readiness for `name`: the live scan, else the cached snapshot (Classic
    /// `reportForProfile`).
    pub fn offline_for(&self, name: &str) -> Option<&OfflineReport> {
        self.offline.get(name)
    }

    /// The offline readiness of every profile that has one.
    pub fn offline(&self) -> &Arc<HashMap<String, OfflineReport>> {
        &self.offline
    }

    pub(super) fn offline_cached_loaded(
        &mut self,
        result: Result<Vec<OfflineReport>, ServiceError>,
    ) {
        // Advisory, like Classic: a failed read shows no cached readiness.
        self.offline_cached = result.unwrap_or_default();
        self.rebuild_offline();
    }

    pub(super) fn scan_offline(&mut self) -> Vec<HealthEffect> {
        if std::mem::replace(&mut self.offline_started, true) {
            return Vec::new();
        }
        vec![HealthEffect::ScanOffline]
    }

    /// Scans again after an uncached hash verify: without the metadata store the
    /// health re-check carries no offline readiness, so only a scan refreshes it.
    pub(super) fn rescan_offline(&mut self) -> Vec<HealthEffect> {
        self.offline_started = false;
        self.scan_offline()
    }

    pub(super) fn offline_scanned(&mut self, result: Result<Vec<OfflineReport>, ServiceError>) {
        // A failed scan (metadata unavailable) keeps the cached readiness.
        if let Ok(reports) = result {
            self.offline_live = Some(reports);
            self.rebuild_offline();
        }
    }

    fn rebuild_offline(&mut self) {
        let mut map: HashMap<String, OfflineReport> = self
            .offline_cached
            .iter()
            .map(|report| (report.profile_name.clone(), report.clone()))
            .collect();
        for report in self.offline_live.iter().flatten() {
            map.insert(report.profile_name.clone(), report.clone());
        }
        self.offline = Arc::new(map);
        self.refresh_visible();
    }
}
