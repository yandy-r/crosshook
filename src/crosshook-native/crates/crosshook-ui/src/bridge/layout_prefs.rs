//! The shell's persisted layout (`[ui].sidebar_collapsed`, `inspector_width`,
//! `console_drawer_height`) and the main window's size (`[ui].window_width`, `window_height`):
//! read with the other `[ui]` preferences in Phase A, written back through the settings service
//! on tokio.
//!
//! Writes are coalesced: [`LayoutWriter::save`] only replaces the latest pending value, and one
//! task writes whatever is newest when it gets to it, so a burst of changes (keyboard resizing)
//! costs one or two writes and the last change always wins. The window size is also debounced:
//! it is written [`WINDOW_WRITE_DEBOUNCE`] after the newest [`LayoutWriter::save_window_size`],
//! once a drag resize has ended. A failed write is logged; the layout still applies for the
//! session. On quit, [`LayoutWriter::flush`] waits (bounded by the exit path) for the last
//! queued layout, window size and palette writes, skipping the debounce.

use std::time::Duration;

use crosshook_app::services::SettingsService;
use crosshook_core::settings::{
    clamp_window_height, clamp_window_width, AppSettingsData, UI_CONSOLE_DRAWER_HEIGHT_MAX,
    UI_CONSOLE_DRAWER_HEIGHT_MIN, UI_INSPECTOR_WIDTH_MAX, UI_INSPECTOR_WIDTH_MIN,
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

/// How long the window size must stay unchanged before it is written: a drag resize reports
/// every step, and only where it ends is worth saving.
pub(super) const WINDOW_WRITE_DEBOUNCE: Duration = Duration::from_millis(300);

/// The main window's size, in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowSize {
    pub width: u32,
    pub height: u32,
}

/// The saved window size in `settings` (already clamped when settings load); `None` unless
/// both dimensions were saved, so the window opens at its centred default.
pub(super) fn window_size(settings: &AppSettingsData) -> Option<WindowSize> {
    Some(WindowSize {
        width: settings.ui.window_width?,
        height: settings.ui.window_height?,
    })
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
    window: watch::Sender<(u64, Option<WindowSize>)>,
    written_window: watch::Receiver<u64>,
    /// Bumped by [`LayoutWriter::flush`] to cut the window size debounce short.
    window_flush: watch::Sender<()>,
}

impl LayoutWriter {
    /// Starts the writer tasks on `handle`. They end when the writers are dropped.
    pub(super) fn spawn(settings: SettingsService, handle: &tokio::runtime::Handle) -> Self {
        Self::spawn_with(settings, handle, WINDOW_WRITE_DEBOUNCE)
    }

    /// Starts the writer tasks with an injected window size `debounce`.
    fn spawn_with(
        settings: SettingsService,
        handle: &tokio::runtime::Handle,
        debounce: Duration,
    ) -> Self {
        let (window, latest_window) = watch::channel::<(u64, Option<WindowSize>)>((0, None));
        let (window_written, written_window) = watch::channel(0);
        let (window_flush, flushes) = watch::channel(());
        handle.spawn(run_window_writer(
            settings.clone(),
            latest_window,
            flushes,
            window_written,
            debounce,
        ));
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
            window,
            written_window,
            window_flush,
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

    /// Queues the main window's size for writing once resizing has paused for
    /// [`WINDOW_WRITE_DEBOUNCE`], replacing any size not yet written.
    pub fn save_window_size(&self, size: WindowSize) {
        self.window.send_modify(|(revision, pending)| {
            *revision += 1;
            *pending = Some(size);
        });
    }

    /// Resolves once the layout, window size and palette saves queued before this call were
    /// written (or their write failed and was logged); a window size still in its debounce is
    /// written at once. Unbounded: the exit path wraps it in
    /// [`super::ui_flush::flush_ui_writers`]'s time limit.
    pub(super) async fn flush(&self) {
        let layout = written_up_to(self.pending.borrow().0, self.written_layout.clone());
        let palette = written_up_to(self.palette.borrow().0, self.written_palette.clone());
        let window = written_up_to(self.window.borrow().0, self.written_window.clone());
        self.window_flush.send_replace(());
        tokio::join!(layout, palette, window);
    }
}

/// Writes the newest window size once no newer one arrived for `debounce`, or at once when a
/// flush asks for it, then reports its revision as written.
async fn run_window_writer(
    settings: SettingsService,
    mut latest: watch::Receiver<(u64, Option<WindowSize>)>,
    mut flushes: watch::Receiver<()>,
    written: watch::Sender<u64>,
    debounce: Duration,
) {
    while latest.changed().await.is_ok() {
        loop {
            tokio::select! {
                changed = tokio::time::timeout(debounce, latest.changed()) => match changed {
                    // A newer size: the resize is still going on, so wait again.
                    Ok(Ok(())) => {}
                    // The writers were dropped, or the size stayed put long enough.
                    Ok(Err(_)) | Err(_) => break,
                },
                _ = flushes.changed() => break,
            }
        }
        let (revision, size) = *latest.borrow_and_update();
        if let Some(size) = size {
            write_window_size(&settings, size).await;
        }
        written.send_replace(revision);
    }
}

async fn write_window_size(settings: &SettingsService, size: WindowSize) {
    runtime::assert_off_ui_thread();
    let result = settings
        .update(move |data| {
            data.ui.window_width = Some(clamp_window_width(size.width));
            data.ui.window_height = Some(clamp_window_height(size.height));
        })
        .await;
    match result {
        Ok(_) => tracing::debug!(?size, "window size saved"),
        Err(error) => tracing::warn!(%error, "window size could not be saved"),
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

    use crosshook_core::settings::{SettingsStore, UI_WINDOW_HEIGHT_MAX, UI_WINDOW_WIDTH_MIN};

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
    fn the_window_size_is_written_once_resizing_pauses_and_survives_a_restart() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::with_base_path(dir.path().to_path_buf());
        assert_eq!(read_startup_prefs_from(&store).window_size, None);
        let rt = runtime();
        let writer = LayoutWriter::spawn_with(
            SettingsService::new(store.clone(), dir.path().join("profiles")),
            rt.handle(),
            Duration::from_millis(20),
        );
        // A drag resize: only where it ends is saved.
        for width in [1000, 1100, 1200] {
            writer.save_window_size(WindowSize { width, height: 700 });
        }
        let last = WindowSize {
            width: 1300,
            height: 750,
        };
        writer.save_window_size(last);
        for _ in 0..200 {
            if read_startup_prefs_from(&store).window_size == Some(last) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(read_startup_prefs_from(&store).window_size, Some(last));
        // Out of range sizes are stored clamped.
        writer.save_window_size(WindowSize {
            width: 1,
            height: u32::MAX,
        });
        rt.block_on(writer.flush());
        let settings = store.load().expect("settings");
        assert_eq!(settings.ui.window_width, Some(UI_WINDOW_WIDTH_MIN));
        assert_eq!(settings.ui.window_height, Some(UI_WINDOW_HEIGHT_MAX));
    }

    #[test]
    fn flush_writes_a_window_size_still_in_its_debounce() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::with_base_path(dir.path().to_path_buf());
        let rt = runtime();
        // A debounce far longer than the test: only the flush can write it in time.
        let writer = LayoutWriter::spawn_with(
            SettingsService::new(store.clone(), dir.path().join("profiles")),
            rt.handle(),
            Duration::from_secs(3600),
        );
        let size = WindowSize {
            width: 1440,
            height: 900,
        };
        writer.save_window_size(size);
        rt.block_on(async {
            tokio::time::timeout(Duration::from_secs(5), writer.flush())
                .await
                .expect("flush skips the debounce");
        });
        assert_eq!(read_startup_prefs_from(&store).window_size, Some(size));
        // Nothing pending: resolves at once.
        rt.block_on(writer.flush());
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
