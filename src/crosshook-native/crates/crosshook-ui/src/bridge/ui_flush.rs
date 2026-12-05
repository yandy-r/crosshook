//! Exit-time flush of the `[ui]` writers that persist in the background (YAN-2713, YAN-1626).
//!
//! [`super::LayoutWriter`] and [`super::pane_prefs::PaneWriter`] write after the UI thread moved
//! on (the pane writer only after a 300 ms quiet period), and [`super::Session`] keeps both for
//! the whole run. [`flush_ui_writers`] runs on the exit path, beside the bounded app shutdown,
//! for every way the event loop ends: a window close, Quit, or a termination signal
//! ([`super::signals`] turns `SIGINT`/`SIGTERM`/`SIGHUP` into a normal quit), and before the
//! Settings restart re-execs (`super::settings::restart_app`). It waits at most
//! [`UI_FLUSH_TIMEOUT`]; a failed write is logged by its writer.

use std::time::Duration;

use super::layout_prefs::LayoutWriter;
use super::pane_prefs::PaneWriter;
use super::runtime;

/// The longest quitting waits for pending `[ui]` writes.
pub(super) const UI_FLUSH_TIMEOUT: Duration = Duration::from_secs(1);

/// Writes what the layout and pane writers still hold and waits for it, at most
/// [`UI_FLUSH_TIMEOUT`]. Returns whether every write was attempted in time. Must run on a tokio
/// worker.
pub(super) async fn flush_ui_writers(layout: &LayoutWriter, panes: &PaneWriter) -> bool {
    runtime::assert_off_ui_thread();
    let flushed = tokio::time::timeout(UI_FLUSH_TIMEOUT, async {
        tokio::join!(layout.flush(), panes.flush());
    })
    .await
    .is_ok();
    if !flushed {
        tracing::warn!("pending layout and pane sizes could not be saved before shutdown");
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

    use super::*;
    use crate::bridge::pane_prefs::{PaneState, WriteBatch};
    use crate::bridge::renderer_policy::read_startup_prefs_from;
    use crate::shell::LayoutPrefs;

    fn layout_writer(dir: &tempfile::TempDir) -> (SettingsStore, LayoutWriter) {
        let store = SettingsStore::with_base_path(dir.path().to_path_buf());
        let service = SettingsService::new(store.clone(), dir.path().join("profiles"));
        let writer = LayoutWriter::spawn(service, &tokio::runtime::Handle::current());
        (store, writer)
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 1)]
    async fn quitting_saves_pane_and_layout_changes_still_pending() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (store, layout) = layout_writer(&dir);
        let panes = PaneWriter::spawn(
            SettingsService::new(store.clone(), dir.path().join("profiles")),
            &tokio::runtime::Handle::current(),
            BTreeMap::new(),
        );
        let prefs = LayoutPrefs {
            sidebar_collapsed: true,
            inspector_width: 400,
            console_drawer_height: 250,
        };
        layout.save(prefs);
        // Well inside the 300 ms debounce window.
        panes.save(
            "library.split",
            PaneState {
                size: 333,
                collapsed: false,
            },
        );

        assert!(flush_ui_writers(&layout, &panes).await);

        let saved = read_startup_prefs_from(&store);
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
        let dir = tempfile::tempdir().expect("tempdir");
        let (_store, layout) = layout_writer(&dir);
        let stuck: WriteBatch = Arc::new(|_| Box::pin(std::future::pending()));
        let panes = PaneWriter::spawn_with(
            stuck,
            &tokio::runtime::Handle::current(),
            BTreeMap::new(),
            Duration::from_secs(3600),
        );
        panes.save(
            "library.split",
            PaneState {
                size: 333,
                collapsed: false,
            },
        );

        let started = std::time::Instant::now();
        assert!(!flush_ui_writers(&layout, &panes).await);
        let waited = started.elapsed();
        assert!(
            waited >= UI_FLUSH_TIMEOUT && waited < UI_FLUSH_TIMEOUT * 3,
            "quitting waited {waited:?}"
        );
    }
}
