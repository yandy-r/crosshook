//! The fake port's gamescope calls: loads and writes (failing, changed on disk
//! or held like the other sections').

use crosshook_view_model::launch::options::GamescopeRecord;
use crosshook_view_model::{ServiceError, ServiceErrorKind};

use super::fake::{refused, Fake};
use crate::bridge::{gamescope_test_load, GamescopeLoad, GamescopeSaveJob, GamescopeSaveOutcome};

impl Fake {
    pub(super) fn gamescope_load(&self, name: &str) -> GamescopeLoad {
        let record: GamescopeRecord = self
            .0
            .borrow()
            .gamescope
            .get(name)
            .cloned()
            .unwrap_or_default();
        gamescope_test_load(&record)
    }

    pub(super) fn gamescope_outcome(&self, job: GamescopeSaveJob) -> GamescopeSaveOutcome {
        let current = self.gamescope_load(&job.name).revision;
        let mut backend = self.0.borrow_mut();
        if let Some(revision) = refused(
            backend.changed,
            job.expected.as_ref(),
            job.keep_mine,
            &current,
        ) {
            return GamescopeSaveOutcome::ChangedOnDisk { revision };
        }
        if std::mem::take(&mut backend.fail) {
            return GamescopeSaveOutcome::Failed(ServiceError::new(
                ServiceErrorKind::Internal,
                "Disk is full.",
            ));
        }
        backend
            .gamescope_saves
            .push((job.name.clone(), job.record.clone()));
        backend.gamescope.insert(job.name, job.record.clone());
        let loaded = gamescope_test_load(&job.record);
        GamescopeSaveOutcome::Committed {
            revision: loaded.revision.clone(),
            loaded: Box::new(loaded),
        }
    }
}
