//! Take-once results of supervised jobs.
//!
//! A service whose job produces a value a caller picks up later (the
//! community sync, the Lutris import batch) keeps those values in a
//! [`TakeOnceResults`], keyed by job id:
//!
//! - Before the job starts, [`TakeOnceResults::claim`] opens its claim. The
//!   job body hands a successful result to [`TakeOnceResults::settle`], which
//!   stores it unless the claim was abandoned and returns the job's
//!   [`Outcome`].
//! - [`TakeOnceResults::take`] hands a result out exactly once, for as long
//!   as it is kept, even after the registry reaped or evicted the job.
//! - The service's awaitable convenience wraps the claim in a
//!   [`ResultWaiter`], which waits for `Finished`, takes the result and reaps
//!   the job when it ends. Dropping it never cancels the job: it only
//!   abandons the claim (a job completing afterwards stores nothing) and
//!   arranges the reap once the job finishes.
//!
//! Only the newest `retention` untaken results are kept ([`DEFAULT_RESULT_RETENTION`]
//! by default): storing a newer result drops the oldest untaken one beyond the
//! bound, so a caller that never takes its result cannot grow the map without
//! limit while the latest results keep their take-once guarantee.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::sync::Mutex;

use super::{JobEventKind, JobEvents, JobId, JobRegistry, Outcome};
use crate::error::{AppError, AppErrorKind};

/// Untaken results retained per [`TakeOnceResults`]; the bound keeps the newest.
pub const DEFAULT_RESULT_RETENTION: usize = 16;

/// Take-once results of supervised jobs, keyed by job id.
///
/// Clones share the slots. The job registry is passed to each call instead of
/// being owned, so one owner stays valid for a service whose registry is
/// swapped (tests replace it to change the retention).
pub struct TakeOnceResults<T> {
    /// Untaken results, oldest first; trimmed to `retention` on insert.
    slots: Arc<Mutex<VecDeque<(JobId, T)>>>,
    /// Fixed text of the `Internal` error for a poisoned slot map or a
    /// succeeded job that stored nothing.
    unavailable: &'static str,
    retention: usize,
}

// Manual `Clone`: the results behind the `Arc` are shared, never cloned.
impl<T> Clone for TakeOnceResults<T> {
    fn clone(&self) -> Self {
        Self {
            slots: Arc::clone(&self.slots),
            unavailable: self.unavailable,
            retention: self.retention,
        }
    }
}

impl<T> TakeOnceResults<T> {
    /// Creates an owner keeping the newest [`DEFAULT_RESULT_RETENTION`]
    /// untaken results; `unavailable` is the fixed text of its result-slot
    /// error.
    pub fn new(unavailable: &'static str) -> Self {
        Self::with_retention(unavailable, DEFAULT_RESULT_RETENTION)
    }

    /// Creates an owner keeping the newest `retention` untaken results.
    /// With `0`, `settle` discards every result before retrieval, so a
    /// succeeded waiter receives the unavailable-result `Internal` error.
    pub fn with_retention(unavailable: &'static str, retention: usize) -> Self {
        Self {
            slots: Arc::new(Mutex::new(VecDeque::new())),
            unavailable,
            retention,
        }
    }

    /// Opens the claim of one job that is about to start. The job body
    /// settles its result against the claim; a waiter holding the same claim
    /// can abandon it.
    pub fn claim(&self) -> ResultClaim {
        ResultClaim {
            abandoned: Arc::new(AtomicBool::new(false)),
        }
    }

    /// The fixed `Internal` error for a poisoned slot map or a succeeded job
    /// that stored no result.
    pub fn unavailable_error(&self) -> AppError {
        AppError::new(AppErrorKind::Internal, self.unavailable)
    }

    /// Stores a succeeded job's `result` under `id` — unless `claim` was
    /// abandoned — and returns the outcome to finish the job with:
    /// `Succeeded` whether or not anything was stored, `Failed` only when the
    /// slot map is poisoned. The cancellation policy stays with the caller:
    /// check the job context first when a cancelled job must store nothing.
    pub fn settle(&self, id: &JobId, result: T, claim: &ResultClaim) -> Outcome {
        let mut slots = match self.slots.lock() {
            Ok(slots) => slots,
            Err(_) => return Outcome::Failed(self.unavailable_error()),
        };
        if claim.is_abandoned() {
            return Outcome::Succeeded;
        }
        slots.push_back((id.clone(), result));
        while slots.len() > self.retention {
            let _ = slots.pop_front();
        }
        Outcome::Succeeded
    }

    /// Takes job `id`'s result once. A job that stored none (failed,
    /// cancelled or abandoned, or pruned by the retention bound) returns
    /// `None`; a kept result is returned even after the registry reaped or
    /// evicted the job.
    ///
    /// # Errors
    /// `Internal` when the slot map is poisoned; `NotFound` when the id has
    /// no kept result and the registry no longer knows the job.
    pub fn take(&self, jobs: &JobRegistry, id: &JobId) -> Result<Option<T>, AppError> {
        let mut slots = self.slots.lock().map_err(|_| self.unavailable_error())?;
        if let Some(position) = slot_position(&slots, id) {
            return Ok(slots.remove(position).map(|(_, result)| result));
        }
        drop(slots);
        jobs.outcome(id)?;
        Ok(None)
    }

    /// Drops job `id`'s kept result, if any: an abandoned job must not leak one.
    fn discard(&self, id: &JobId) {
        if let Ok(mut slots) = self.slots.lock() {
            if let Some(position) = slot_position(&slots, id) {
                slots.remove(position);
            }
        }
    }

    /// Number of untaken results.
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.slots.lock().map_or(0, |slots| slots.len())
    }

    /// Whether no untaken result is kept.
    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// The awaitable side needs `T: Send` so the futures it produces are `Send`
/// for callers that spawn them.
impl<T: Send + 'static> TakeOnceResults<T> {
    /// Waits for job `id`'s `Finished` on `events`, then takes its result:
    /// the result after `Succeeded` (or the slot error when none was
    /// stored), the job's error after `Failed`, and `Cancelled` after
    /// `Cancelled` or when the stream closed first.
    pub async fn take_after_finish(
        &self,
        jobs: &JobRegistry,
        id: &JobId,
        events: &mut JobEvents,
    ) -> Result<T, AppError> {
        while let Some(event) = events.recv().await {
            if let JobEventKind::Finished(outcome) = event.kind {
                return match outcome {
                    Outcome::Succeeded => {
                        self.take(jobs, id)?.ok_or_else(|| self.unavailable_error())
                    }
                    Outcome::Failed(error) => Err(error),
                    Outcome::Cancelled => Err(AppError::cancelled()),
                };
            }
        }
        Err(AppError::cancelled())
    }

    /// A [`ResultWaiter`] for job `id` holding `claim`: the awaitable side of
    /// the result.
    pub fn waiter(&self, jobs: JobRegistry, id: JobId, claim: ResultClaim) -> ResultWaiter<T> {
        ResultWaiter {
            results: self.clone(),
            jobs,
            id,
            claim,
        }
    }
}

fn slot_position<T>(slots: &VecDeque<(JobId, T)>, id: &JobId) -> Option<usize> {
    slots.iter().position(|(stored, _)| stored == id)
}

/// One job's claim on a result slot, shared by the job body (which settles
/// its result against it) and its waiter (which may abandon it).
#[derive(Clone)]
pub struct ResultClaim {
    abandoned: Arc<AtomicBool>,
}

impl ResultClaim {
    /// Whether the job's waiter gave the claim up, so no result is stored.
    pub fn is_abandoned(&self) -> bool {
        self.abandoned.load(Ordering::Acquire)
    }

    fn abandon(&self) {
        self.abandoned.store(true, Ordering::Release);
    }
}

/// The awaitable side of one job's result: waits for `Finished`, takes the
/// result and reaps the job.
///
/// Dropping a waiter never cancels the job. It abandons the claim (a job
/// completing afterwards stores nothing), discards any stored result, and
/// reaps the job: at once when it already finished, otherwise from a
/// background task once it does.
pub struct ResultWaiter<T> {
    results: TakeOnceResults<T>,
    jobs: JobRegistry,
    id: JobId,
    claim: ResultClaim,
}

impl<T: Send + 'static> ResultWaiter<T> {
    /// The job id the result is keyed by.
    pub fn id(&self) -> &JobId {
        &self.id
    }

    /// Waits for the job's `Finished` on `events` and takes its result
    /// ([`TakeOnceResults::take_after_finish`]). The job is reaped when this
    /// returns, on every path.
    pub async fn wait(self, events: &mut JobEvents) -> Result<T, AppError> {
        self.results
            .take_after_finish(&self.jobs, &self.id, events)
            .await
        // `self` drops here: the claim is abandoned (nothing is left to
        // store), a taken result leaves nothing to discard, and the job is reaped.
    }
}

impl<T> Drop for ResultWaiter<T> {
    fn drop(&mut self) {
        self.claim.abandon();
        self.results.discard(&self.id);
        let jobs = self.jobs.clone();
        let id = self.id.clone();
        match jobs.outcome(&id) {
            Ok(Some(_)) => {
                let _ = jobs.reap(&id);
            }
            Ok(None) => {
                if let (Ok(mut events), Ok(runtime)) =
                    (jobs.subscribe(&id), tokio::runtime::Handle::try_current())
                {
                    drop(runtime.spawn(async move {
                        while let Some(event) = events.recv().await {
                            if matches!(event.kind, JobEventKind::Finished(_)) {
                                break;
                            }
                        }
                        let _ = jobs.reap(&id);
                    }));
                }
            }
            Err(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jobs::JobSpec;

    fn id(name: &str) -> JobId {
        JobId::from_string(name)
    }

    #[test]
    fn a_settled_result_is_taken_once_and_survives_an_unknown_job() {
        let jobs = JobRegistry::default();
        let results = TakeOnceResults::new("result is unavailable");
        let claim = results.claim();
        assert_eq!(results.settle(&id("job"), 7, &claim), Outcome::Succeeded);

        assert_eq!(results.take(&jobs, &id("job")).unwrap(), Some(7));
        // The registry never knew the job, so the second take is `NotFound`.
        assert_eq!(
            results.take(&jobs, &id("job")).unwrap_err().kind(),
            AppErrorKind::NotFound
        );
    }

    #[test]
    fn an_abandoned_claim_stores_nothing_but_still_succeeds() {
        let jobs = JobRegistry::default();
        let results = TakeOnceResults::new("result is unavailable");
        let claim = results.claim();
        let waiter = results.waiter(jobs.clone(), id("job"), claim.clone());
        assert!(!claim.is_abandoned());
        drop(waiter);
        assert!(claim.is_abandoned());

        assert_eq!(results.settle(&id("job"), 7, &claim), Outcome::Succeeded);
        assert!(results.is_empty());
    }

    #[test]
    fn retention_keeps_the_newest_untaken_results_only() {
        let jobs = JobRegistry::default();
        let results = TakeOnceResults::with_retention("result is unavailable", 2);
        for name in ["old", "middle", "new"] {
            let id = id(name);
            assert_eq!(
                results.settle(&id, name, &results.claim()),
                Outcome::Succeeded
            );
        }
        assert_eq!(results.len(), 2);
        assert_eq!(results.take(&jobs, &id("new")).unwrap(), Some("new"));
        assert_eq!(results.take(&jobs, &id("middle")).unwrap(), Some("middle"));
        assert_eq!(
            results.take(&jobs, &id("old")).unwrap_err().kind(),
            AppErrorKind::NotFound
        );
        assert!(results.is_empty());
    }

    #[test]
    fn a_taken_result_frees_its_slot_so_retention_never_evicts_it() {
        let jobs = JobRegistry::default();
        let results = TakeOnceResults::with_retention("result is unavailable", 1);
        let first = id("first");
        let claim = results.claim();
        results.settle(&first, 1, &claim);
        assert_eq!(results.take(&jobs, &first).unwrap(), Some(1));
        let second = id("second");
        results.settle(&second, 2, &claim);
        assert_eq!(results.len(), 1);
        assert_eq!(results.take(&jobs, &second).unwrap(), Some(2));
    }

    #[test]
    fn zero_retention_stores_nothing() {
        let jobs = JobRegistry::default();
        let results = TakeOnceResults::with_retention("result is unavailable", 0);
        let claim = results.claim();
        assert_eq!(results.settle(&id("job"), 7, &claim), Outcome::Succeeded);
        assert!(results.is_empty());
        assert_eq!(
            results.take(&jobs, &id("job")).unwrap_err().kind(),
            AppErrorKind::NotFound
        );
    }

    #[tokio::test]
    async fn a_dropped_waiter_reaps_a_running_job_once_it_finishes() {
        let jobs = JobRegistry::default();
        let results: TakeOnceResults<()> = TakeOnceResults::new("result is unavailable");
        let handle = jobs
            .start(JobSpec::new("test"), |ctx| async move {
                ctx.cancelled().await;
                Outcome::Cancelled
            })
            .unwrap();
        let job_id = handle.id().clone();
        let mut events = handle.into_events();
        let waiter = results.waiter(jobs.clone(), job_id.clone(), results.claim());
        drop(waiter);
        assert_eq!(jobs.job_counts(), (1, 0), "dropping never cancels the job");

        jobs.cancel(&job_id).unwrap();
        while events.recv().await.is_some() {}
        // The waiter's background reaper reaps once it has seen `Finished`.
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while jobs.job_counts() != (0, 0) {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
    }
}
