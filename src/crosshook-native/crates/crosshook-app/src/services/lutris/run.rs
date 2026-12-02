//! A started Lutris import batch as its caller sees it: typed per-entry
//! progress, then exactly one `Finished`.
//!
//! The batch job publishes two streams. The registry channel carries the
//! generic job events (a [`JobProgress`] per entry, a closing log line, then
//! `Finished`). A dedicated unbounded channel carries the typed
//! [`LutrisImportProgress`] of each entry; it is created before the job
//! starts and the sender lives inside the writer commit, so by the time
//! `Finished` is published every entry report is already buffered.

use std::collections::VecDeque;

use tokio::sync::mpsc;

use crosshook_core::profile::LutrisImportProgress;

use crate::jobs::{JobEventKind, JobEvents, JobId, JobRegistry, Outcome};
use crate::log_tail::LogBatch;

/// One event of a running Lutris import batch; `Finished` is always last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LutrisImportEvent {
    /// An entry reached its terminal status, in submission order.
    Entry(LutrisImportProgress),
    /// Job log output, or a notice that the receiver fell behind.
    Log(LogBatch),
    /// The batch ended. It follows every [`Self::Entry`], the one
    /// `profiles-changed` event (when a profile was written) and the result
    /// being stored, so a caller that sees it can take the result.
    Finished(Outcome),
}

/// A started Lutris import batch: its typed event stream, subscribed before
/// the job began, and the job id its result is taken by.
///
/// Dropping a run before it yielded [`LutrisImportEvent::Finished`] leaves
/// the job running to completion (there is no cancellation) and its result
/// stays available through `LutrisService::import_result` until taken.
pub struct LutrisImportRun {
    id: JobId,
    events: JobEvents,
    progress: mpsc::UnboundedReceiver<LutrisImportProgress>,
    /// Events yielded out of band, returned before anything new.
    pending: VecDeque<LutrisImportEvent>,
    jobs: JobRegistry,
    done: bool,
}

impl LutrisImportRun {
    pub(super) fn new(
        id: JobId,
        events: JobEvents,
        progress: mpsc::UnboundedReceiver<LutrisImportProgress>,
        jobs: JobRegistry,
    ) -> Self {
        Self {
            id,
            events,
            progress,
            pending: VecDeque::new(),
            jobs,
            done: false,
        }
    }

    /// The job id: the key the batch result is taken by.
    pub fn job_id(&self) -> &JobId {
        &self.id
    }

    /// The next event: every [`LutrisImportEvent::Entry`] in order (with
    /// [`LutrisImportEvent::Log`] batches interleaved), then exactly one
    /// [`LutrisImportEvent::Finished`], then `None`. The generic job
    /// progress is not repeated here; each entry report carries the same
    /// `index`/`total`. The job is reaped before `Finished` is returned.
    pub async fn next(&mut self) -> Option<LutrisImportEvent> {
        if let Some(event) = self.pending.pop_front() {
            return Some(event);
        }
        if self.done {
            return None;
        }
        loop {
            // Buffered entry reports go first, so none is reported after `Finished`.
            if let Ok(progress) = self.progress.try_recv() {
                return Some(LutrisImportEvent::Entry(progress));
            }
            tokio::select! {
                progress = self.progress.recv() => match progress {
                    Some(progress) => return Some(LutrisImportEvent::Entry(progress)),
                    // The sender was dropped with the commit: only `Finished` can follow.
                    None => return self.await_finish().await,
                },
                event = self.events.recv() => match event.map(|event| event.kind) {
                    Some(JobEventKind::Log(batch)) => {
                        return Some(LutrisImportEvent::Log(batch));
                    }
                    Some(JobEventKind::Progress(_)) => {}
                    Some(JobEventKind::Finished(outcome)) => {
                        self.finish(outcome);
                        return self.pending.pop_front();
                    }
                    None => {
                        self.done = true;
                        return None;
                    }
                },
            }
        }
    }

    /// Waits for `Finished` once the entry channel is closed, keeping any
    /// log lines ahead of it.
    async fn await_finish(&mut self) -> Option<LutrisImportEvent> {
        while let Some(event) = self.events.recv().await {
            match event.kind {
                JobEventKind::Log(batch) => self.pending.push_back(LutrisImportEvent::Log(batch)),
                JobEventKind::Progress(_) => {}
                JobEventKind::Finished(outcome) => {
                    self.finish(outcome);
                    break;
                }
            }
        }
        self.done = true;
        self.pending.pop_front()
    }

    /// Collects the entry reports still buffered, reaps the job and queues
    /// `Finished` behind them.
    fn finish(&mut self, outcome: Outcome) {
        while let Ok(progress) = self.progress.try_recv() {
            self.pending.push_back(LutrisImportEvent::Entry(progress));
        }
        if let Err(error) = self.jobs.reap(&self.id) {
            tracing::debug!(%error, "Lutris import job was already reaped");
        }
        self.done = true;
        self.pending.push_back(LutrisImportEvent::Finished(outcome));
    }
}

static_assertions::assert_impl_all!(LutrisImportRun: Send);
