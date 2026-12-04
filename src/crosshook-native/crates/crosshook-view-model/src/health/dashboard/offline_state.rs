//! Offline readiness state (Classic `useOfflineReadiness`): the cached snapshots paint
//! first, and one live scan per page starts when the startup readiness job has ended.
//! An uncached hash verify (no usable metadata store) scans again; scans never
//! overlap, and requests made while one runs collapse into one trailing scan.

use std::collections::HashMap;
use std::sync::Arc;

use super::{HealthDashboard, HealthEffect, HealthIntent};
use crate::health::offline::{HashCheck, OfflineReport};
use crate::{ServiceError, ViewModel};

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
        self.start_offline_scan()
    }

    /// A finished hash verification. The readiness score and its blocking reasons
    /// count the hash, so a success re-checks the profile. Without a usable
    /// metadata store (an `uncached` result) the health re-check carries no
    /// offline readiness, so the offline scan runs again too.
    pub(super) fn hash_verified(
        &mut self,
        name: String,
        result: Result<HashCheck, ServiceError>,
    ) -> Vec<HealthEffect> {
        let verified = result.is_ok();
        let uncached = result.as_ref().is_ok_and(|check| check.uncached);
        self.hashes.insert(name.clone(), Some(result));
        if !verified {
            return Vec::new();
        }
        let mut effects = self.reduce(HealthIntent::Recheck(name));
        if uncached {
            self.offline_started = true;
            if self.offline_scanning {
                self.offline_rescan = true;
            } else {
                effects.extend(self.start_offline_scan());
            }
        }
        effects
    }

    fn start_offline_scan(&mut self) -> Vec<HealthEffect> {
        self.offline_scanning = true;
        vec![HealthEffect::ScanOffline]
    }

    pub(super) fn offline_scanned(
        &mut self,
        result: Result<Vec<OfflineReport>, ServiceError>,
    ) -> Vec<HealthEffect> {
        self.offline_scanning = false;
        // A failed scan keeps the readiness already shown.
        if let Ok(reports) = result {
            self.offline_live = Some(reports);
            self.rebuild_offline();
        }
        if std::mem::take(&mut self.offline_rescan) {
            return self.start_offline_scan();
        }
        Vec::new()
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
