//! Lutris import service: read-only library preview and the import of the
//! selected entries as one supervised batch job over the shared writer.

mod batch;
mod import;
mod run;

use crosshook_core::profile::{LutrisImportResult, ProfileStore};

use super::ProfileWriter;
use crate::jobs::{JobRegistry, TakeOnceResults};

pub use batch::{LUTRIS_IMPORT_JOB_KEY, LUTRIS_IMPORT_JOB_KIND};
pub use run::{LutrisImportEvent, LutrisImportRun};

/// Async application service over the Lutris library importer.
///
/// Clones share the profile store, the single [`ProfileWriter`] and the app
/// [`JobRegistry`], so an import serializes with every other profile write
/// and publishes the shared `Imported` event. One batch runs at a time
/// (exclusive [`LUTRIS_IMPORT_JOB_KEY`]); its result stays available through
/// [`LutrisService::import_result`] until taken.
#[derive(Clone)]
pub struct LutrisService {
    profiles: ProfileStore,
    writer: ProfileWriter,
    jobs: JobRegistry,
    /// Successful batch results by job id, until taken once.
    import_results: TakeOnceResults<LutrisImportResult>,
}

impl LutrisService {
    /// Builds the service from the shared profile store, the shared profile
    /// writer and the app job registry the batch jobs run on.
    pub fn new(profiles: ProfileStore, writer: ProfileWriter, jobs: JobRegistry) -> Self {
        Self {
            profiles,
            writer,
            jobs,
            import_results: TakeOnceResults::new(batch::IMPORT_RESULT_UNAVAILABLE),
        }
    }

    #[cfg(test)]
    pub(crate) fn jobs(&self) -> &JobRegistry {
        &self.jobs
    }
}

static_assertions::assert_impl_all!(LutrisService: Clone, Send, Sync);

#[cfg(test)]
mod tests;
