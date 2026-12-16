//! Exit-time flush of the settings writer that persists in the background.
//!
//! [`super::PrefsWriter`] persists UI settings after the UI thread moves on. [`flush_prefs`]
//! runs on the exit path, beside the bounded app shutdown, for every way the event loop ends: a
//! window close, Quit, or a termination signal ([`super::signals`] turns
//! `SIGINT`/`SIGTERM`/`SIGHUP` into a normal quit), and before the Settings restart re-execs
//! (`super::settings::restart_app`). It waits at most [`UI_FLUSH_TIMEOUT`]; a failed write is
//! logged by the writer.

use std::future::Future;
use std::time::Duration;

use super::prefs_writer::PrefsWriter;
use super::runtime;

/// The longest quitting waits for pending UI settings writes.
pub(super) const UI_FLUSH_TIMEOUT: Duration = Duration::from_secs(1);

/// Writes what the settings writer still holds and waits for it, at most [`UI_FLUSH_TIMEOUT`].
/// Returns whether the write was attempted in time. Must run on a tokio worker.
pub(super) async fn flush_prefs(writer: &PrefsWriter) -> bool {
    flush_prefs_until(writer, tokio::time::sleep(UI_FLUSH_TIMEOUT)).await
}

/// Shared implementation of [`flush_prefs`] with an injectable deadline so tests synchronize on
/// the write or deadline directly instead of racing the wall-clock quit timeout.
async fn flush_prefs_until(writer: &PrefsWriter, deadline: impl Future<Output = ()>) -> bool {
    runtime::assert_off_ui_thread();
    let flushed = tokio::select! {
        biased;
        () = writer.flush() => true,
        () = deadline => false,
    };
    if !flushed {
        tracing::warn!("pending UI settings could not be saved before shutdown");
    }
    flushed
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)] // #[tokio::test] drives the runtime from a test thread, never a UI thread
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use crosshook_app::services::SettingsService;
    use crosshook_core::settings::SettingsStore;
    use crosshook_view_model::settings::{RendererChoice, SettingsPatch};

    use super::*;
    use crate::bridge::pane_prefs::PaneState;
    use crate::bridge::prefs_writer::WriteBatch;
    use crate::bridge::renderer_policy::read_startup_prefs_from;
    use crate::shell::LayoutPrefs;

    #[tokio::test(flavor = "multi_thread", worker_threads = 1)]
    async fn quitting_saves_pending_ui_settings_including_the_last_selection_and_settings_page() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::with_base_path(dir.path().to_path_buf());
        let profiles = dir.path().join("profiles");
        let profile_store = crosshook_core::profile::ProfileStore::with_base_path(profiles.clone());
        for name in ["first", "last"] {
            profile_store
                .save_without_companion(name, &Default::default())
                .unwrap();
        }
        let writer = PrefsWriter::spawn(
            SettingsService::new(store.clone(), profiles),
            &tokio::runtime::Handle::current(),
            BTreeMap::new(),
        );
        let prefs = LayoutPrefs {
            sidebar_collapsed: true,
            inspector_width: 400,
            console_drawer_height: 250,
        };
        // Every save is well inside the 300 ms debounce window.
        writer.save_layout(prefs);
        writer.save_pane(
            "library.split",
            PaneState {
                size: 333,
                collapsed: false,
            },
        );
        writer.record_last_used_profile("first".into());
        writer.record_last_used_profile("last".into());
        let page = writer.save_settings(SettingsPatch {
            renderer: Some(RendererChoice::Gl),
            ..Default::default()
        });

        // Wait for the queued flush to finish instead of racing the 1 s production quit deadline
        // against concurrent filesystem syncs in the full test suite.
        assert!(flush_prefs_until(&writer, std::future::pending()).await);

        assert_eq!(page.await, Ok(()));
        let saved = read_startup_prefs_from(&store);
        let settings = store.load().unwrap();
        assert_eq!(settings.last_used_profile, "last");
        assert_eq!(settings.ui.renderer.as_str(), RendererChoice::Gl.as_str());
        assert_eq!(saved.layout, prefs);
        assert_eq!(
            saved.panes.get("library.split"),
            Some(&PaneState {
                size: 333,
                collapsed: false
            })
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 1)]
    async fn a_write_that_never_finishes_cannot_hold_up_quitting() {
        assert_eq!(UI_FLUSH_TIMEOUT, Duration::from_secs(1));

        let began = Arc::new(tokio::sync::Notify::new());
        let began_write = Arc::clone(&began);
        let stuck: WriteBatch = Arc::new(move |_| {
            let began = Arc::clone(&began_write);
            Box::pin(async move {
                began.notify_one();
                std::future::pending().await
            })
        });
        let writer = PrefsWriter::spawn_with(
            stuck,
            &tokio::runtime::Handle::current(),
            BTreeMap::new(),
            Duration::from_secs(3600),
        );
        writer.save_pane(
            "library.split",
            PaneState {
                size: 333,
                collapsed: false,
            },
        );

        let (expire, deadline) = tokio::sync::oneshot::channel::<()>();
        let flushing = tokio::spawn(async move {
            flush_prefs_until(&writer, async {
                let _ = deadline.await;
            })
            .await
        });

        began.notified().await;
        tokio::task::yield_now().await;
        assert!(
            !flushing.is_finished(),
            "flush must wait for the deadline while a write is still running"
        );
        expire.send(()).expect("deadline receiver waiting");
        assert!(!flushing.await.expect("flush task"));
    }
}
