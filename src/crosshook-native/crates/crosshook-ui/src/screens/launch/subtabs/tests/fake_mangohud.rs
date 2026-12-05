//! The fake port's MangoHud calls: loads and writes (failing, changed on disk
//! or held like the other sections').

use crosshook_view_model::launch::options::MangoHudRecord;
use crosshook_view_model::{ServiceError, ServiceErrorKind};

use super::fake::{refused, Fake};
use crate::bridge::{mangohud_test_load, MangoHudLoad, MangoHudSaveJob, MangoHudSaveOutcome};

impl Fake {
    pub(super) fn mangohud_load(&self, name: &str) -> MangoHudLoad {
        let record: MangoHudRecord = self
            .0
            .borrow()
            .mangohud
            .get(name)
            .cloned()
            .unwrap_or_default();
        mangohud_test_load(&record)
    }

    pub(super) fn mangohud_outcome(&self, job: MangoHudSaveJob) -> MangoHudSaveOutcome {
        let current = self.mangohud_load(&job.name).revision;
        let mut backend = self.0.borrow_mut();
        if let Some(revision) = refused(
            backend.changed,
            job.expected.as_ref(),
            job.keep_mine,
            &current,
        ) {
            return MangoHudSaveOutcome::ChangedOnDisk { revision };
        }
        if std::mem::take(&mut backend.fail) {
            return MangoHudSaveOutcome::Failed(ServiceError::new(
                ServiceErrorKind::Internal,
                "Disk is full.",
            ));
        }
        backend
            .mangohud_saves
            .push((job.name.clone(), job.record.clone()));
        backend.mangohud.insert(job.name, job.record.clone());
        let loaded = mangohud_test_load(&job.record);
        MangoHudSaveOutcome::Committed {
            revision: loaded.revision.clone(),
            loaded: Box::new(loaded),
        }
    }
}
