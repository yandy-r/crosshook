//! The live favorites overlay (Classic `overlayFavorites`): a favorite toggle changes
//! the ★ column and the favorites-first order without re-validating any profile.

use std::collections::BTreeSet;
use std::sync::Arc;

use super::HealthDashboard;
use crate::health::model::Report;
use crate::ServiceError;

/// `report` with its favorite flag from `favorites`; a report without metadata (store
/// unavailable) is left as is, like Classic.
pub(super) fn overlay(report: &Arc<Report>, favorites: Option<&BTreeSet<String>>) -> Arc<Report> {
    let Some(favorites) = favorites else {
        return report.clone();
    };
    let live = favorites.contains(&report.name);
    match &report.metadata {
        Some(meta) if meta.is_favorite != live => {
            let mut report = report.as_ref().clone();
            if let Some(meta) = report.metadata.as_mut() {
                meta.is_favorite = live;
            }
            Arc::new(report)
        }
        _ => report.clone(),
    }
}

impl HealthDashboard {
    pub(super) fn favorites_loaded(&mut self, result: Result<Vec<String>, ServiceError>) {
        // A failed read keeps the flags shown.
        let Ok(names) = result else {
            return;
        };
        self.favorites = Some(Arc::new(names.into_iter().collect()));
        if let Some(summary) = self.summary.clone() {
            self.apply_summary(summary);
        }
    }
}
