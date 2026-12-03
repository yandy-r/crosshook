use crosshook_core::community::CommunityTapSyncResult;

use super::persist::{check_cancelled, finalize_sync_results};
use super::{CommunityService, COMMUNITY_SYNC_JOB_KIND};
use crate::jobs::{JobContext, JobHandle, JobId, JobProgress, JobSpec, Outcome, ResultClaim};
use crate::services::run_blocking;
use crate::{AppError, AppErrorKind};

/// Fixed text of the `Internal` error for an unavailable sync result slot.
pub(super) const SYNC_RESULT_UNAVAILABLE: &str = "community sync result is unavailable";

impl CommunityService {
    /// Starts a cancellable sync; simultaneous requests queue instead of conflicting.
    /// `start_sync` callers take their result through [`Self::sync_result`].
    pub fn start_sync(&self) -> Result<JobHandle, AppError> {
        self.start_sync_inner().map(|(handle, _)| handle)
    }

    /// Starts a sync job and returns its handle with the claim its result is
    /// settled against; a waiter holding the claim can abandon it.
    fn start_sync_inner(&self) -> Result<(JobHandle, ResultClaim), AppError> {
        let service = self.clone();
        let claim = self.sync_results.claim();
        let job_claim = claim.clone();
        let handle = self.jobs.start(
            JobSpec::new(COMMUNITY_SYNC_JOB_KIND),
            move |ctx| async move {
                match service.run_sync(&ctx).await {
                    Ok(result) => {
                        // A cancel requested while the work ran wins: nothing is stored.
                        if ctx.is_cancelled() {
                            return Outcome::Cancelled;
                        }
                        service.sync_results.settle(ctx.id(), result, &job_claim)
                    }
                    Err(error) if error.kind() == AppErrorKind::Cancelled => Outcome::Cancelled,
                    Err(error) => Outcome::Failed(error),
                }
            },
        )?;
        Ok((handle, claim))
    }

    /// Waits for synchronization, takes its result and reaps the job on every outcome.
    /// Dropping this waiter abandons the result and arranges terminal job cleanup,
    /// but it does **not** cancel the job: the sync keeps running in the
    /// background to completion. Cancel explicitly through the [`JobHandle`]
    /// from [`Self::start_sync`] or the job registry.
    pub async fn sync(&self) -> Result<Vec<CommunityTapSyncResult>, AppError> {
        let (handle, claim) = self.start_sync_inner()?;
        let id = handle.id().clone();
        let mut events = handle.into_events();
        self.sync_results
            .waiter(self.jobs.clone(), id, claim)
            .wait(&mut events)
            .await
    }

    /// Takes a successful job's result once, even after its registry outcome is
    /// evicted; unknown ids without a result return `NotFound`.
    pub fn sync_result(&self, id: &JobId) -> Result<Option<Vec<CommunityTapSyncResult>>, AppError> {
        self.sync_results.take(&self.jobs, id)
    }

    async fn run_sync(&self, ctx: &JobContext) -> Result<Vec<CommunityTapSyncResult>, AppError> {
        report_phase(ctx, 0, "Waiting to sync community taps");
        let _lock = tokio::select! {
            biased;
            () = ctx.cancelled() => return Err(AppError::cancelled()),
            lock = self.sync_lock.lock() => lock,
        };
        check_cancelled(ctx)?;
        let settings = self.settings.clone();
        let settings = run_blocking(move || Ok(settings.load()?)).await?;
        check_cancelled(ctx)?;
        if settings.offline_mode {
            return Err(AppError::new(
                AppErrorKind::Unavailable,
                "offline mode is enabled",
            ));
        }
        report_phase(ctx, 1, "Syncing community taps");
        let runner = (self.runner_factory)(ctx.cancel_token().clone());
        let results = self
            .taps
            .sync_many_with_runner(&settings.community_taps, runner)
            .await?;
        check_cancelled(ctx)?;
        report_phase(ctx, 2, "Updating the community catalog");
        let metadata = self.metadata.clone();
        let ctx = ctx.clone();
        run_blocking(move || finalize_sync_results(&metadata, results, &ctx)).await
    }
}

fn report_phase(ctx: &JobContext, current: u64, message: &str) {
    ctx.progress(JobProgress {
        current,
        total: Some(3),
        message: Some(message.to_owned()),
    });
}
