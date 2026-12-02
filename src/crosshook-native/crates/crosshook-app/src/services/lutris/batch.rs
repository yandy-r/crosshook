//! One selected Lutris import batch as a supervised job.
//!
//! The job body is one writer commit
//! ([`ProfileWriter::import_lutris_with_progress`](crate::services::ProfileWriter::import_lutris_with_progress)),
//! so the batch holds the shared write lock from its first entry to its one
//! `Imported` event, and every entry's terminal status is reported as it is
//! settled. The job holds the exclusive [`LUTRIS_IMPORT_JOB_KEY`]: a second
//! start while one runs fails with `Conflict` and writes and publishes
//! nothing. There is no cancellation API; only app shutdown can end a batch
//! early, and a commit that already landed still counts as completed.

use tokio::sync::mpsc;

use crosshook_core::profile::{
    LutrisImportEntry, LutrisImportOutcome, LutrisImportProgress, LutrisImportResult,
};

use super::run::LutrisImportRun;
use super::LutrisService;
use crate::jobs::{
    JobContext, JobEvents, JobId, JobKey, JobProgress, JobSpec, Outcome, ResultClaim,
};
use crate::services::process::conflict_as;
use crate::services::profiles::ProfileCommit;
use crate::{AppError, AppErrorKind};

/// `JobSpec::kind` of a Lutris import batch job.
pub const LUTRIS_IMPORT_JOB_KIND: &str = "lutris-import";
/// Exclusive `JobKey` of a Lutris import batch job: one batch runs at a time.
pub const LUTRIS_IMPORT_JOB_KEY: &str = "lutris-import";

/// Fixed text of the `Internal` error for an unavailable import result slot.
pub(super) const IMPORT_RESULT_UNAVAILABLE: &str = "Lutris import result is unavailable";

const MSG_IMPORT_RUNNING: &str = "a Lutris import is already running";

/// A batch started by [`LutrisService::start_import_inner`].
pub(super) struct StartedBatch {
    pub(super) id: JobId,
    /// Registry events, subscribed before the job began.
    pub(super) events: JobEvents,
    /// The job's result claim: the awaitable waiter wraps it, so a dropped
    /// waiter discards the result; the typed run drops it and keeps the result.
    pub(super) claim: ResultClaim,
    /// Typed entry reports, subscribed before the job began.
    pub(super) progress: mpsc::UnboundedReceiver<LutrisImportProgress>,
}

impl LutrisService {
    /// Starts one selected `entries` batch as a supervised `lutris-import`
    /// job and returns its typed event stream, subscribed before the job
    /// began so no entry report is missed.
    ///
    /// # Errors
    /// `Conflict` while another batch runs (the registry's conflict text is
    /// replaced by a Lutris-specific one), or `Unavailable` without a
    /// runtime; nothing is written, spawned or published then.
    pub fn start_import(
        &self,
        entries: Vec<LutrisImportEntry>,
    ) -> Result<LutrisImportRun, AppError> {
        let StartedBatch {
            id,
            events,
            claim: _,
            progress,
        } = self.start_import_inner(entries)?;
        Ok(LutrisImportRun::new(
            id,
            events,
            progress,
            self.jobs.clone(),
        ))
    }

    pub(super) fn start_import_inner(
        &self,
        entries: Vec<LutrisImportEntry>,
    ) -> Result<StartedBatch, AppError> {
        let (progress_tx, progress) = mpsc::unbounded_channel();
        let service = self.clone();
        let claim = self.import_results.claim();
        let job_claim = claim.clone();
        let handle = self
            .jobs
            .start(
                JobSpec::new(LUTRIS_IMPORT_JOB_KIND).with_key(JobKey::new(LUTRIS_IMPORT_JOB_KEY)),
                move |ctx| async move {
                    if ctx.is_cancelled() {
                        return Outcome::Cancelled;
                    }
                    match service.run_batch(&ctx, entries, progress_tx).await {
                        // A commit that landed wins over a cancel requested
                        // meanwhile: its profiles and event are already out.
                        Ok(result) => service.import_results.settle(ctx.id(), result, &job_claim),
                        Err(error) if error.kind() == AppErrorKind::Cancelled => Outcome::Cancelled,
                        Err(error) => Outcome::Failed(error),
                    }
                },
            )
            .map_err(|error| conflict_as(error, MSG_IMPORT_RUNNING))?;
        let id = handle.id().clone();
        Ok(StartedBatch {
            id,
            events: handle.into_events(),
            claim,
            progress,
        })
    }

    /// Takes a successful batch's result once, even after its registry
    /// outcome was reaped or evicted. A job that ended without storing one
    /// (failed, cancelled or abandoned) returns `None`.
    ///
    /// # Errors
    /// `NotFound` for unknown ids.
    pub fn import_result(&self, id: &JobId) -> Result<Option<LutrisImportResult>, AppError> {
        self.import_results.take(&self.jobs, id)
    }

    /// The job body: one writer commit over the whole batch, each entry
    /// reported as it settles, then a closing summary line.
    async fn run_batch(
        &self,
        ctx: &JobContext,
        entries: Vec<LutrisImportEntry>,
        progress_tx: mpsc::UnboundedSender<LutrisImportProgress>,
    ) -> Result<LutrisImportResult, AppError> {
        let reporter = ctx.clone();
        let result = self
            .writer
            .import_lutris_with_progress(entries, move |progress| {
                report(&reporter, &progress_tx, &progress);
            })
            .await
            .map(ProfileCommit::into_output)?;
        ctx.log(vec![format!(
            "Lutris import finished: {} imported, {} skipped, {} failed",
            result.imported_count, result.skipped_count, result.failed_count
        )]);
        Ok(result)
    }
}

/// Forwards one entry report on the typed channel and, for generic job
/// consumers, as a registry progress report with fixed text: names and
/// error texts travel only on the typed channel.
fn report(
    ctx: &JobContext,
    progress_tx: &mpsc::UnboundedSender<LutrisImportProgress>,
    progress: &LutrisImportProgress,
) {
    let _ = progress_tx.send(progress.clone());
    ctx.progress(JobProgress {
        current: progress.index as u64 + 1,
        total: Some(progress.total as u64),
        message: Some(outcome_label(progress.outcome).to_string()),
    });
}

fn outcome_label(outcome: LutrisImportOutcome) -> &'static str {
    match outcome {
        LutrisImportOutcome::Imported => "Lutris entry imported",
        LutrisImportOutcome::Skipped => "Lutris entry skipped",
        LutrisImportOutcome::Failed => "Lutris entry failed",
    }
}
