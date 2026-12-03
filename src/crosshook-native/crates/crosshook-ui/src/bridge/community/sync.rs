use std::rc::Rc;

use crosshook_app::bootstrap::BootstrappedApp;
use crosshook_app::jobs::{JobHandle, JobId};
use crosshook_view_model::community::taps::{Intent, Progress, SyncResult};
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use futures_util::stream::{self, LocalBoxStream, StreamExt as _};

use super::super::session::run_on;
use super::super::{EventSource, JobOutcome, JobStream, JobUpdate};
use super::view_tap;

/// A sync started by this screen, with a handle scoped to the one job.
pub struct StartedSync {
    /// The job's stable identity for a keyed subscription.
    pub id: String,
    /// Request cancellation. The feed still publishes the terminal outcome.
    pub cancel: Rc<dyn Fn()>,
    /// The feed was subscribed before the job began.
    pub feed: SyncFeed,
}

impl StartedSync {
    pub(super) fn new(app: BootstrappedApp, handle: JobHandle) -> Self {
        let id = handle.id().clone();
        let cancel = handle.cancel_token().clone();
        Self {
            id: id.as_str().to_owned(),
            cancel: Rc::new(move || cancel.cancel()),
            feed: SyncFeed(Box::pin(stream::unfold(
                (app, id, JobStream::from(handle)),
                |(app, id, mut stream)| async move {
                    let intent = loop {
                        match stream.next().await? {
                            JobUpdate::Log(_) => continue,
                            JobUpdate::Progress {
                                current,
                                total,
                                message,
                            } => {
                                break Intent::SyncProgress(Progress {
                                    current,
                                    total,
                                    message,
                                });
                            }
                            JobUpdate::Finished(outcome) => {
                                break Intent::SyncFinished(
                                    finish(&app, id.clone(), outcome).await,
                                );
                            }
                        }
                    };
                    Some((intent, (app, id, stream)))
                },
            ))),
        }
    }

    /// Build a sync driven by a test stream and a cancellation callback.
    #[cfg(any(test, feature = "test-support"))]
    pub fn scripted(
        id: String,
        cancel: Rc<dyn Fn()>,
        stream: LocalBoxStream<'static, Intent>,
    ) -> Self {
        Self {
            id,
            cancel,
            feed: SyncFeed(stream),
        }
    }
}

/// Progress followed by a terminal result, expressed as tap-model intents.
pub struct SyncFeed(LocalBoxStream<'static, Intent>);

impl EventSource for SyncFeed {
    type Item = Intent;

    async fn next(&mut self) -> Option<Intent> {
        self.0.next().await
    }
}

async fn finish(
    app: &BootstrappedApp,
    id: JobId,
    outcome: JobOutcome,
) -> Result<SyncResult, ServiceError> {
    let worker = app.clone();
    run_on(app, async move {
        let result = match outcome {
            JobOutcome::Succeeded => worker
                .services()
                .community
                .sync_result(&id)
                .map_err(ServiceError::from)
                .and_then(|result| {
                    let taps = result.ok_or_else(|| {
                        ServiceError::new(
                            ServiceErrorKind::Internal,
                            "The sync result is unavailable",
                        )
                    })?;
                    Ok(SyncResult::Complete(
                        taps.into_iter()
                            .filter(|tap| tap.from_cache)
                            .map(|tap| view_tap(tap.workspace.subscription))
                            .collect(),
                    ))
                }),
            JobOutcome::Cancelled => Ok(SyncResult::Cancelled),
            JobOutcome::Failed(error) => Err(error),
        };
        // The retained job may already have been evicted by the registry.
        let _ = worker.jobs().reap(&id);
        result
    })
    .await?
}
