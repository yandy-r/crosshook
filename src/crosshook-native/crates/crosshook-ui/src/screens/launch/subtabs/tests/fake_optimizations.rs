//! The fake port's Optimizations calls: loads, writes (failing, changed on
//! disk or held like the other sections') and preset actions that rewrite the
//! profile's record as the preset services do.

use std::future::ready;

use crosshook_view_model::launch::options::optimizations::presets::bundled_key;
use crosshook_view_model::launch::options::OptimizationsRecord;
use crosshook_view_model::{ServiceError, ServiceErrorKind};

use super::fake::{refused, Fake};
use crate::bridge::{
    optimizations_test_load, LocalFuture, OptimizationPresetAction, OptimizationsLoad,
    OptimizationsSaveJob, OptimizationsSaveOutcome,
};

impl Fake {
    pub(super) fn optimizations_load(&self, name: &str) -> OptimizationsLoad {
        let record = self
            .0
            .borrow()
            .optimizations
            .get(name)
            .cloned()
            .unwrap_or_default();
        optimizations_test_load(&record)
    }

    pub(super) fn optimizations_outcome(
        &self,
        job: OptimizationsSaveJob,
    ) -> OptimizationsSaveOutcome {
        let current = self.optimizations_load(&job.name).revision;
        let mut backend = self.0.borrow_mut();
        if let Some(revision) = refused(
            backend.changed,
            job.expected.as_ref(),
            job.keep_mine,
            &current,
        ) {
            return OptimizationsSaveOutcome::ChangedOnDisk { revision };
        }
        if std::mem::take(&mut backend.fail) {
            return OptimizationsSaveOutcome::Failed(ServiceError::new(
                ServiceErrorKind::Internal,
                "Disk is full.",
            ));
        }
        backend
            .optimization_saves
            .push((job.name.clone(), job.record.clone()));
        backend.optimizations.insert(job.name, job.record.clone());
        let loaded = optimizations_test_load(&job.record);
        OptimizationsSaveOutcome::Committed {
            revision: loaded.revision.clone(),
            loaded: Box::new(loaded),
        }
    }

    /// `outcome` at once, or once released while the backend holds writes.
    pub(super) fn held_or_ready<T: 'static>(&self, outcome: T) -> LocalFuture<T> {
        let mut backend = self.0.borrow_mut();
        if backend.hold {
            let (release, released) = tokio::sync::oneshot::channel();
            backend.held.push(release);
            return Box::pin(async move {
                let _ = released.await;
                outcome
            });
        }
        Box::pin(ready(outcome))
    }

    /// Rewrites the profile's record as the preset services do.
    pub(super) fn apply_preset(&self, action: OptimizationPresetAction) -> OptimizationsLoad {
        let name = match &action {
            OptimizationPresetAction::Bundled { name, .. }
            | OptimizationPresetAction::Saved { name, .. }
            | OptimizationPresetAction::Manual { name, .. } => name.clone(),
        };
        {
            let mut backend = self.0.borrow_mut();
            backend.preset_actions.push(action.clone());
            let bundled = backend.bundled.clone();
            let record: &mut OptimizationsRecord =
                backend.optimizations.entry(name.clone()).or_default();
            let (key, ids) = match action {
                OptimizationPresetAction::Bundled { preset_id, .. } => {
                    let ids = bundled
                        .iter()
                        .find(|preset| preset.preset_id == preset_id)
                        .map(|preset| preset.enabled_option_ids.clone())
                        .unwrap_or_default();
                    (bundled_key(&preset_id), ids)
                }
                OptimizationPresetAction::Saved { key, .. } => {
                    let ids = record.presets.get(&key).cloned().unwrap_or_default();
                    (key, ids)
                }
                OptimizationPresetAction::Manual {
                    preset_name,
                    enabled_option_ids,
                    ..
                } => (preset_name, enabled_option_ids),
            };
            record.presets.insert(key.clone(), ids.clone());
            record.active_preset = key;
            record.enabled_option_ids = ids;
        }
        self.optimizations_load(&name)
    }
}
