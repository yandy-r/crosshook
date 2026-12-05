//! The shell's persisted layout (`[ui].sidebar_collapsed`, `inspector_width`,
//! `console_drawer_height`): read with the other `[ui]` preferences in Phase A, written back
//! through the settings service on tokio.
//!
//! Writes are coalesced: [`LayoutWriter::save`] only replaces the latest pending value, and one
//! task writes whatever is newest when it gets to it, so a burst of changes (keyboard resizing)
//! costs one or two writes and the last change always wins. A failed write is logged; the
//! layout still applies for the session. On quit, [`LayoutWriter::flush`] waits (bounded by the
//! exit path) for the last queued layout and palette writes.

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
///
/// Each queue carries a revision that its task reports back once the write for it was
/// attempted, so [`LayoutWriter::flush`] can wait for exactly the saves queued before it.
#[derive(Clone)]
pub struct LayoutWriter {
    pending: watch::Sender<(u64, Option<LayoutPrefs>)>,
    written_layout: watch::Receiver<u64>,
    palette: watch::Sender<(u64, Vec<String>)>,
    written_palette: watch::Receiver<u64>,
}

impl LayoutWriter {
    /// Starts the writer tasks on `handle`. They end when the writers are dropped.
    pub(super) fn spawn(settings: SettingsService, handle: &tokio::runtime::Handle) -> Self {
        let (pending, mut latest) = watch::channel::<(u64, Option<LayoutPrefs>)>((0, None));
        let (written, written_layout) = watch::channel(0);
        let layout_settings = settings.clone();
        handle.spawn(async move {
            while latest.changed().await.is_ok() {
                let (revision, prefs) = *latest.borrow_and_update();
                if let Some(prefs) = prefs {
                    write(&layout_settings, prefs).await;
                }
                written.send_replace(revision);
            }
        });
        let (palette, mut latest) = watch::channel((0, Vec::new()));
        let (written, written_palette) = watch::channel(0);
        handle.spawn(async move {
            while latest.changed().await.is_ok() {
                let (revision, recent) = latest.borrow_and_update().clone();
                write_palette(&settings, recent).await;
                written.send_replace(revision);
            }
        });
        Self {
            pending,
            written_layout,
            palette,
            written_palette,
        }
    }

    /// Queues `prefs` for writing, replacing any value not yet written.
    pub fn save(&self, prefs: LayoutPrefs) {
        self.pending.send_modify(|(revision, pending)| {
            *revision += 1;
            *pending = Some(prefs);
        });
    }

    /// Queues the latest palette recency without blocking the UI thread.
    pub fn save_palette(&self, recent: Vec<String>) {
        self.palette.send_modify(|(revision, pending)| {
            *revision += 1;
            *pending = recent;
        });
    }

    /// Resolves once the layout and palette saves queued before this call were written (or
    /// their write failed and was logged). Unbounded: the exit path wraps it in
    /// [`super::ui_flush::flush_ui_writers`]'s time limit.
    pub(super) async fn flush(&self) {
        let layout = written_up_to(self.pending.borrow().0, self.written_layout.clone());
        let palette = written_up_to(self.palette.borrow().0, self.written_palette.clone());
        tokio::join!(layout, palette);
    }
}

/// Waits until `written` reports `wanted`; returns early if the writer task is gone.
async fn written_up_to(wanted: u64, mut written: watch::Receiver<u64>) {
    let _ = written.wait_for(|revision| *revision >= wanted).await;
}

async fn write_palette(settings: &SettingsService, recent: Vec<String>) {
    runtime::assert_off_ui_thread();
    if let Err(error) = settings
        .update(move |data| data.ui.palette_recent = recent)
        .await
    {
        tracing::warn!(%error, "palette recency could not be saved; it applies until exit");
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
    fn flush_writes_a_layout_saved_just_before_quit() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::with_base_path(dir.path().to_path_buf());
        let rt = runtime();
        let writer = LayoutWriter::spawn(
            SettingsService::new(store.clone(), dir.path().join("profiles")),
            rt.handle(),
        );
        let changed = LayoutPrefs {
            sidebar_collapsed: true,
            inspector_width: 420,
            console_drawer_height: 260,
        };
        writer.save(changed);
        // No polling: the flush alone guarantees the write landed.
        rt.block_on(writer.flush());
        assert_eq!(read_startup_prefs_from(&store).layout, changed);

        // Nothing pending: resolves at once.
        rt.block_on(writer.flush());
    }

    #[test]
    fn palette_recency_survives_restart_and_preserves_unknown_settings() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::with_base_path(dir.path().to_path_buf());
        assert!(read_startup_prefs_from(&store).palette_recent.is_empty());
        std::fs::write(
            store.settings_path(),
            "[ui]\nfuture_key = true\npalette_recent = [\"route:future\", \"route:library\"]\n",
        )
        .expect("settings fixture");
        assert_eq!(
            read_startup_prefs_from(&store).palette_recent,
            ["route:library"]
        );

        let expected = vec!["route:health".to_owned(), "route:library".to_owned()];
        let service = SettingsService::new(store.clone(), dir.path().join("profiles"));
        let rt = runtime();
        let writer = LayoutWriter::spawn(service, rt.handle());
        writer.save_palette(vec!["route:settings".into()]);
        writer.save_palette(expected.clone());
        rt.block_on(writer.flush());
        assert_eq!(read_startup_prefs_from(&store).palette_recent, expected);
        assert!(std::fs::read_to_string(store.settings_path())
            .unwrap()
            .contains("future_key = true"));

        writer.save_palette(Vec::new());
        rt.block_on(writer.flush());
        assert!(read_startup_prefs_from(&store).palette_recent.is_empty());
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
