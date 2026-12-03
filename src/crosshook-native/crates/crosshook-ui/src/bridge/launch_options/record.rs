//! The record-section plumbing shared by the launch sub-tabs that autosave one
//! profile section as a plain record (Optimizations, and the MangoHud and
//! Gamescope panels): the load the tab adopts, the write it hands the port and
//! what that write did. Every write is one `ProfileWriter` section save behind
//! the shared revision check ([`super::super::profile_write::save_section_checked`]);
//! section saves leave the cached health snapshot alone.

use crosshook_app::bootstrap::BootstrappedApp;
use crosshook_app::WriteOrigin;
use crosshook_core::profile::GameProfile;
use crosshook_view_model::profile::autosave::RevisionHash;
use crosshook_view_model::ServiceError;

use super::super::profile_editor::{load_for_edit, ProfileBase};
use super::super::profile_write::{revision_of, save_section_checked, WriteRefusal};

/// A section record as the tab loads it.
#[derive(Debug, Clone)]
pub struct RecordLoad<R> {
    /// The backend profile the record was read from.
    pub base: ProfileBase,
    /// The section, as the tab holds it.
    pub record: R,
    /// Revision of the file as loaded.
    pub revision: RevisionHash,
}

/// One autosave write of a section record.
#[derive(Debug, Clone)]
pub struct RecordSaveJob<R> {
    /// Runtime-only correlation token derived from the save request id.
    pub origin: WriteOrigin,
    /// Saved profile name (trimmed).
    pub name: String,
    /// The record to write.
    pub record: R,
    /// The revision the file must still have; `None` skips the check.
    pub expected: Option<RevisionHash>,
    /// Write onto the file as it is now ("Keep my changes").
    pub keep_mine: bool,
}

/// What a section write did.
#[derive(Debug)]
pub enum RecordSaveOutcome<R> {
    /// Written; the record as re-read and the revision.
    Committed {
        /// Re-read record and base.
        loaded: Box<RecordLoad<R>>,
        /// Its revision.
        revision: RevisionHash,
    },
    /// Nothing written: the file changed since the machine last saw it.
    ChangedOnDisk {
        /// The file's revision now.
        revision: RevisionHash,
    },
    /// Nothing written, or the write failed.
    Failed(ServiceError),
}

/// How one section maps onto a profile.
pub(super) struct SectionMap<R> {
    /// The section of a profile, as the tab holds it.
    pub extract: fn(&GameProfile) -> R,
    /// The profile with the record as its section, as the writer leaves it.
    pub apply: fn(&GameProfile, &R) -> GameProfile,
}

impl<R> SectionMap<R> {
    /// `profile` as a load.
    pub(super) fn load(&self, profile: GameProfile) -> RecordLoad<R> {
        let record = (self.extract)(&profile);
        let revision = revision_of(profile.clone());
        RecordLoad {
            base: ProfileBase(profile),
            record,
            revision,
        }
    }

    /// The revision of `base` with `record` applied.
    pub(super) fn revision(&self, base: &ProfileBase, record: &R) -> RevisionHash {
        revision_of((self.apply)(&base.0, record))
    }

    /// `name`'s section as the editor loads the profile.
    pub(super) async fn read(
        &self,
        app: &BootstrappedApp,
        name: String,
    ) -> Result<RecordLoad<R>, ServiceError> {
        Ok(self.load(load_for_edit(app, name).await?))
    }

    /// One autosave of `job` through the revision-checked flow; `section` is
    /// the `ProfileWriter` section save of `job.record`.
    pub(super) async fn write<F>(
        &self,
        app: &BootstrappedApp,
        job: RecordSaveJob<R>,
        section: F,
    ) -> RecordSaveOutcome<R>
    where
        R: Send + Sync,
        F: std::future::Future<Output = Result<(), crosshook_app::AppError>> + Send,
    {
        let RecordSaveJob {
            name,
            record,
            expected,
            keep_mine,
            ..
        } = job;
        let apply = self.apply;
        let saved = save_section_checked(
            app,
            name,
            expected.as_ref(),
            keep_mine,
            |disk| apply(disk, &record),
            section,
        )
        .await;
        match saved {
            Ok(profile) => {
                let loaded = Box::new(self.load(profile));
                RecordSaveOutcome::Committed {
                    revision: loaded.revision.clone(),
                    loaded,
                }
            }
            Err(WriteRefusal::ChangedOnDisk { revision }) => {
                RecordSaveOutcome::ChangedOnDisk { revision }
            }
            Err(WriteRefusal::Failed(error)) => RecordSaveOutcome::Failed(error),
        }
    }
}
