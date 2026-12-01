//! [`ViewModeWriter`]: writes `[ui] library_view_mode` in the order the user
//! picked, off the UI thread.
//!
//! One task on the app runtime takes requests from an unbounded channel and
//! writes them one at a time, so two quick toggles can never land out of
//! order (spawning a write per toggle could). Each request gets its own reply,
//! which the view-model turns into a notice when the write failed.

use crosshook_app::services::SettingsService;
use crosshook_core::settings::LibraryViewMode as StoredViewMode;
use crosshook_view_model::library::LibraryViewMode;
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use tokio::sync::{mpsc, oneshot};

use crate::bridge::runtime;

type Request = (LibraryViewMode, oneshot::Sender<Result<(), ServiceError>>);

/// Ordered writer of the library view mode. Cheap to clone; the task ends
/// when every clone is dropped.
#[derive(Clone)]
pub(super) struct ViewModeWriter {
    requests: mpsc::UnboundedSender<Request>,
}

impl ViewModeWriter {
    /// Starts the writer task on `handle`.
    pub(super) fn spawn(settings: SettingsService, handle: &tokio::runtime::Handle) -> Self {
        let (requests, mut queue) = mpsc::unbounded_channel::<Request>();
        handle.spawn(async move {
            while let Some((mode, reply)) = queue.recv().await {
                runtime::assert_off_ui_thread();
                let stored = StoredViewMode::from(mode);
                let result = settings
                    .update(move |data| data.ui.library_view_mode = Some(stored))
                    .await
                    .map(|_| ())
                    .map_err(ServiceError::from);
                // The screen may be gone; the write still happened.
                let _ = reply.send(result);
            }
        });
        Self { requests }
    }

    /// Queues `mode`; resolves when it is written. Never blocks: sending on an
    /// unbounded channel is a non-blocking operation.
    pub(super) fn save(
        &self,
        mode: LibraryViewMode,
    ) -> impl std::future::Future<Output = Result<(), ServiceError>> + 'static {
        let (reply, answer) = oneshot::channel();
        let queued = self.requests.send((mode, reply)).is_ok();
        async move {
            if !queued {
                return Err(shutting_down());
            }
            answer.await.unwrap_or_else(|_| Err(shutting_down()))
        }
    }
}

fn shutting_down() -> ServiceError {
    ServiceError::new(ServiceErrorKind::Cancelled, "CrossHook is shutting down")
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)] // drives the async writer from a test thread, never a UI thread
mod tests {
    use crosshook_core::settings::SettingsStore;

    use super::*;

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("runtime")
    }

    fn service(store: &SettingsStore, dir: &std::path::Path) -> SettingsService {
        SettingsService::new(store.clone(), dir.join("profiles"))
    }

    #[test]
    fn the_last_pick_wins_and_survives_a_restart() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::with_base_path(dir.path().to_path_buf());
        let rt = runtime();
        let writer = ViewModeWriter::spawn(service(&store, dir.path()), rt.handle());
        let picks = [
            LibraryViewMode::List,
            LibraryViewMode::Grid,
            LibraryViewMode::List,
            LibraryViewMode::Grid,
            LibraryViewMode::List,
        ];
        let saves: Vec<_> = picks.iter().map(|&mode| writer.save(mode)).collect();
        for save in saves {
            rt.block_on(save).expect("saved");
        }
        // A new process reads the stored value.
        let reread = SettingsStore::with_base_path(dir.path().to_path_buf());
        assert_eq!(
            reread.load().expect("load").ui.library_view_mode,
            Some(StoredViewMode::List)
        );
        let raw = std::fs::read_to_string(reread.settings_path()).expect("raw");
        assert!(raw.contains("library_view_mode = \"list\""), "{raw}");
    }

    #[test]
    fn a_failed_write_is_reported_and_the_writer_keeps_going() {
        let dir = tempfile::tempdir().expect("tempdir");
        let blocked = dir.path().join("blocked");
        std::fs::write(&blocked, b"").expect("block");
        let store = SettingsStore::with_base_path(blocked.join("config"));
        let rt = runtime();
        let writer = ViewModeWriter::spawn(service(&store, dir.path()), rt.handle());
        let first = rt.block_on(writer.save(LibraryViewMode::List));
        assert!(first.is_err(), "{first:?}");
        let second = rt.block_on(writer.save(LibraryViewMode::Grid));
        assert!(second.is_err(), "still answering: {second:?}");
    }
}
