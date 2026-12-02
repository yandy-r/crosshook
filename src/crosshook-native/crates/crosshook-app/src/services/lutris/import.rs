//! Lutris preview and the awaitable import over the batch job.
//!
//! `import_profiles` is the Classic convenience: it starts the supervised
//! batch and waits for it, taking the result or discarding it. The native UI
//! drives the same job through [`LutrisService::start_import`] and reads the
//! typed per-entry progress instead.

use std::path::PathBuf;

use crosshook_core::profile::lutris_import::preview_lutris_import;
use crosshook_core::profile::{LutrisImportEntry, LutrisImportPreview, LutrisImportResult};

use super::LutrisService;
use crate::services::run_blocking;
use crate::AppError;

impl LutrisService {
    /// Scans the Lutris library at `directory` (or the discovered default
    /// root) and previews importable entries without writing anything.
    /// A missing library is not an error: the preview is empty and carries a
    /// diagnostic.
    ///
    /// # Errors
    /// Pipeline failures only (task panic or cancellation).
    pub async fn prepare_import(
        &self,
        directory: Option<PathBuf>,
    ) -> Result<LutrisImportPreview, AppError> {
        let profiles = self.profiles.clone();
        run_blocking(move || {
            preview_lutris_import(directory, Some(&profiles)).map_err(AppError::from)
        })
        .await
    }

    /// Imports the selected `entries` as one supervised batch and waits for
    /// it. Per-entry failures and skipped entries are reported in the result,
    /// not as errors; one `Imported` event is published with the written
    /// names, nothing when no profile was written.
    ///
    /// Dropping this future does not cancel the batch: it keeps running in
    /// the background and its result is discarded once it completes.
    ///
    /// # Errors
    /// `Conflict` while another batch is running (nothing is written or
    /// published); writer pipeline failures (cancellation).
    pub async fn import_profiles(
        &self,
        entries: Vec<LutrisImportEntry>,
    ) -> Result<LutrisImportResult, AppError> {
        let started = self.start_import_inner(entries)?;
        let mut events = started.events;
        // The per-entry reports have no reader here.
        drop(started.progress);
        self.import_results
            .waiter(self.jobs.clone(), started.id, started.claim)
            .wait(&mut events)
            .await
    }
}
