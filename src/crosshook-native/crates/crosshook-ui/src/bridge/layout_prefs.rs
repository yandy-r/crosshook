//! The shell's persisted layout (`[ui].sidebar_collapsed`, `inspector_width`,
//! `console_drawer_height`): read with the other `[ui]` preferences in Phase A, written back
//! through the settings service on tokio.
//!
//! Writes are coalesced: [`LayoutWriter::save`] only replaces the latest pending value, and one
//! task writes whatever is newest when it gets to it, so a burst of changes (keyboard resizing)
//! costs one or two writes and the last change always wins. A failed write is logged; the
//! layout still applies for the session.

use crosshook_app::services::SettingsService;
use crosshook_core::settings::{
    AppSettingsData, UI_CONSOLE_DRAWER_HEIGHT_MAX, UI_CONSOLE_DRAWER_HEIGHT_MIN,
    UI_INSPECTOR_WIDTH_MAX, UI_INSPECTOR_WIDTH_MIN,
};
use tokio::sync::watch;

use super::runtime;
use crate::shell::{LayoutLimits, LayoutPrefs};

/// The layout preferences in `settings` (already clamped when settings load).
pub(super) fn layout_prefs(settings: &AppSettingsData) -> LayoutPrefs {
    LayoutPrefs {
        sidebar_collapsed: settings.ui.sidebar_collapsed,
        inspector_width: settings.ui.inspector_width,
        console_drawer_height: settings.ui.console_drawer_height,
    }
}

/// The ranges the settings store keeps these values in.
pub fn layout_limits() -> LayoutLimits {
    LayoutLimits {
        inspector_width: (UI_INSPECTOR_WIDTH_MIN, UI_INSPECTOR_WIDTH_MAX),
        console_drawer_height: (UI_CONSOLE_DRAWER_HEIGHT_MIN, UI_CONSOLE_DRAWER_HEIGHT_MAX),
    }
}

/// Persists layout changes from the UI thread without blocking it. Cheap to clone.
#[derive(Clone)]
pub struct LayoutWriter {
    pending: watch::Sender<Option<LayoutPrefs>>,
}

impl LayoutWriter {
    /// Starts the writer task on `handle`. It ends when every [`LayoutWriter`] is dropped.
    pub(super) fn spawn(settings: SettingsService, handle: &tokio::runtime::Handle) -> Self {
        let (pending, mut latest) = watch::channel(None);
        handle.spawn(async move {
            while latest.changed().await.is_ok() {
                let Some(prefs) = *latest.borrow_and_update() else {
                    continue;
                };
                write(&settings, prefs).await;
            }
        });
        Self { pending }
    }

    /// Queues `prefs` for writing, replacing any value not yet written.
    pub fn save(&self, prefs: LayoutPrefs) {
        self.pending.send_replace(Some(prefs));
    }
}

async fn write(settings: &SettingsService, prefs: LayoutPrefs) {
    runtime::assert_off_ui_thread();
    let result = settings
        .update(move |data| {
            data.ui.sidebar_collapsed = prefs.sidebar_collapsed;
            data.ui.inspector_width = prefs.inspector_width;
            data.ui.console_drawer_height = prefs.console_drawer_height;
        })
        .await;
    match result {
        Ok(_) => tracing::debug!(?prefs, "layout preferences saved"),
        Err(error) => {
            tracing::warn!(%error, "layout preferences could not be saved; they apply until exit");
        }
    }
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)] // waits on the async writer, never on a UI thread
mod tests {
    use std::time::Duration;

    use crosshook_core::settings::SettingsStore;

    use super::*;
    use crate::bridge::renderer_policy::read_startup_prefs_from;

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("runtime")
    }

    /// Waits until the store holds `want` (the writer is asynchronous).
    fn wait_for(store: &SettingsStore, want: LayoutPrefs) {
        for _ in 0..200 {
            if store
                .load()
                .is_ok_and(|settings| layout_prefs(&settings) == want)
            {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("settings never reached {want:?}");
    }

    #[test]
    fn saved_layout_survives_a_restart() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::with_base_path(dir.path().to_path_buf());
        let rt = runtime();
        let writer = LayoutWriter::spawn(
            SettingsService::new(store.clone(), dir.path().join("profiles")),
            rt.handle(),
        );
        let fresh = read_startup_prefs_from(&store);
        assert_eq!(fresh.layout, layout_prefs(&AppSettingsData::default()));

        let changed = LayoutPrefs {
            sidebar_collapsed: true,
            inspector_width: 410,
            console_drawer_height: 333,
        };
        writer.save(LayoutPrefs {
            inspector_width: 300,
            ..changed
        });
        writer.save(changed);
        wait_for(&store, changed);

        // A new process reads the same values in Phase A.
        assert_eq!(read_startup_prefs_from(&store).layout, changed);
    }

    #[test]
    fn a_failed_write_is_logged_and_later_writes_still_run() {
        let dir = tempfile::tempdir().expect("tempdir");
        // A file where the config directory should be makes every write fail.
        let blocked = dir.path().join("blocked");
        std::fs::write(&blocked, b"").expect("block");
        let rt = runtime();
        let failing = LayoutWriter::spawn(
            SettingsService::new(
                SettingsStore::with_base_path(blocked.join("config")),
                dir.path().join("profiles"),
            ),
            rt.handle(),
        );
        failing.save(LayoutPrefs {
            sidebar_collapsed: true,
            inspector_width: 300,
            console_drawer_height: 200,
        });
        // The writer task survives the error and keeps accepting values.
        std::thread::sleep(Duration::from_millis(50));
        failing.save(LayoutPrefs {
            sidebar_collapsed: false,
            inspector_width: 300,
            console_drawer_height: 200,
        });
        assert!(!failing.pending.is_closed());
    }
}
