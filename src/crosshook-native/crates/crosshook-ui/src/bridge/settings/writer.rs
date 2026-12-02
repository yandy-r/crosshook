//! [`SettingsWriter`]: debounced, merged section saves on tokio.
//!
//! One task owns the queue. Saves for a section that arrive inside
//! [`super::SAVE_DEBOUNCE`] merge into one write (newest field wins);
//! every waiter is answered with the reloaded snapshot, and the model
//! ignores the stale ids. Writes run sequentially, so two sections can
//! never interleave a load-modify-save.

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
}

impl SettingsWriter {
    /// Starts the writer task on `handle`.
    pub fn spawn(session: Session, handle: &tokio::runtime::Handle) -> Self {
        let (requests, mut queue) = mpsc::unbounded_channel::<QueuedSave>();
        handle.spawn(async move {
            while let Some(first) = queue.recv().await {
                let mut pending: BTreeMap<SettingsSection, QueuedSave> = BTreeMap::new();
                insert(&mut pending, first);
                // Debounce: keep merging until the queue stays quiet.
                loop {
                    match tokio::time::timeout(super::SAVE_DEBOUNCE, queue.recv()).await {
                        Ok(Some(next)) => insert(&mut pending, next),
                        Ok(None) => break,
                        Err(_) => break,
                    }
                }
                for (_, save) in pending {
                    let result = write_one(&session, save.patch).await;
                    for reply in save.replies {
                        let _ = reply.send(result.clone());
                    }
                }
            }
        });
        Self { requests }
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
