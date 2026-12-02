//! [`SettingsWriter`]: debounced, merged section saves on tokio.
//!
//! One task owns the queue. Saves for a section that arrive inside
//! [`super::SAVE_DEBOUNCE`] merge into one write (newest field wins);
//! every waiter is answered with the reloaded snapshot, and the model
//! ignores the stale ids. Writes run sequentially, so two sections can
//! never interleave a load-modify-save. [`SettingsWriter::flush`]
//! writes everything pending at once (Restart now flushes first, so a
//! renderer/profiles edit inside the debounce window still persists).

use std::collections::BTreeMap;

use crosshook_view_model::settings::{SaveId, SettingsPatch, SettingsSection, SettingsSnapshot};
use crosshook_view_model::ServiceError;
use tokio::sync::{mpsc, oneshot};

use super::{apply_patch, load_snapshot, merge_patch, QueuedSave};
use crate::bridge::Session;

/// Queues section saves for debounced writing. Cheap to clone; the
/// task ends when every clone is dropped.
#[derive(Clone)]
pub struct SettingsWriter {
    requests: mpsc::UnboundedSender<QueuedSave>,
    flushes: mpsc::UnboundedSender<oneshot::Sender<()>>,
}

impl SettingsWriter {
    /// Starts the writer task on `handle`.
    pub fn spawn(session: Session, handle: &tokio::runtime::Handle) -> Self {
        let (requests, mut queue) = mpsc::unbounded_channel::<QueuedSave>();
        let (flushes, mut flush_queue) = mpsc::unbounded_channel::<oneshot::Sender<()>>();
        handle.spawn(async move {
            let mut pending: BTreeMap<SettingsSection, QueuedSave> = BTreeMap::new();
            loop {
                // Wait for work, a flush, or the debounce deadline.
                let deadline = tokio::time::sleep(super::SAVE_DEBOUNCE);
                tokio::pin!(deadline);
                let flushed = tokio::select! {
                    next = queue.recv() => {
                        match next {
                            Some(save) => {
                                insert(&mut pending, save);
                                continue;
                            }
                            // Shutdown: drain what is still debounced
                            // instead of silently discarding the last
                            // edit (the runtime grace covers the write).
                            None => {
                                write_all(&session, &mut pending).await;
                                break;
                            }
                        }
                    }
                    flush = flush_queue.recv() => {
                        match flush {
                            Some(ack) => {
                                write_all(&session, &mut pending).await;
                                let _ = ack.send(());
                                continue;
                            }
                            None => {
                                write_all(&session, &mut pending).await;
                                break;
                            }
                        }
                    }
                    _ = &mut deadline, if !pending.is_empty() => false,
                };
                let _ = flushed;
                write_all(&session, &mut pending).await;
            }
        });
        Self { requests, flushes }
    }

    /// Queues `patch` for `section`; resolves with the reloaded
    /// snapshot once the debounced write lands.
    pub fn save(
        &self,
        section: SettingsSection,
        id: SaveId,
        patch: SettingsPatch,
    ) -> impl std::future::Future<Output = Result<SettingsSnapshot, ServiceError>> + 'static {
        let (reply, answer) = oneshot::channel();
        let queued = self
            .requests
            .send(QueuedSave {
                section,
                id,
                patch,
                replies: vec![reply],
            })
            .is_ok();
        async move {
            if !queued {
                return Err(super::shutting_down());
            }
            answer.await.unwrap_or_else(|_| Err(super::shutting_down()))
        }
    }

    /// Writes every pending save now and resolves once they land.
    /// Resolves immediately when nothing is pending or the writer is
    /// gone (shutdown: the restart that follows is moot).
    pub fn flush(&self) -> impl std::future::Future<Output = ()> + 'static {
        let (ack, answer) = oneshot::channel();
        let queued = self.flushes.send(ack).is_ok();
        async move {
            if queued {
                let _ = answer.await;
            }
        }
    }
}

async fn write_all(session: &Session, pending: &mut BTreeMap<SettingsSection, QueuedSave>) {
    for (_, save) in std::mem::take(pending) {
        let result = write_one(session, save.patch).await;
        for reply in save.replies {
            let _ = reply.send(result.clone());
        }
    }
}

fn insert(pending: &mut BTreeMap<SettingsSection, QueuedSave>, save: QueuedSave) {
    match pending.get_mut(&save.section) {
        Some(existing) => {
            merge_patch(&mut existing.patch, save.patch);
            existing.id = save.id;
            existing.replies.extend(save.replies);
        }
        None => {
            pending.insert(save.section, save);
        }
    }
}

async fn write_one(
    session: &Session,
    patch: SettingsPatch,
) -> Result<SettingsSnapshot, ServiceError> {
    session
        .app()
        .services()
        .settings
        .update(move |data| apply_patch(data, &patch))
        .await
        .map_err(ServiceError::from)?;
    load_snapshot(session.clone()).await
}
