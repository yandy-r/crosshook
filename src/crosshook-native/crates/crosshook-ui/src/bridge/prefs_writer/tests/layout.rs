//! The shell layout, window size and palette recency through the one writer.

use std::time::Duration;

use crosshook_core::settings::{
    AppSettingsData, SettingsStore, UI_WINDOW_HEIGHT_MAX, UI_WINDOW_WIDTH_MIN,
};

use super::{runtime, settings_writer, wait_until, SHORT};
use crate::bridge::layout_prefs::{layout_prefs, WindowSize};
use crate::bridge::renderer_policy::read_startup_prefs_from;
use crate::shell::LayoutPrefs;

#[test]
fn saved_layout_survives_a_restart() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = SettingsStore::with_base_path(dir.path().to_path_buf());
    let rt = runtime();
    let writer = settings_writer(&store, &dir, rt.handle(), SHORT);
    let fresh = read_startup_prefs_from(&store);
    assert_eq!(fresh.layout, layout_prefs(&AppSettingsData::default()));

    let changed = LayoutPrefs {
        sidebar_collapsed: true,
        inspector_width: 410,
        console_drawer_height: 333,
    };
    writer.save_layout(LayoutPrefs {
        inspector_width: 300,
        ..changed
    });
    writer.save_layout(changed);
    wait_until("the saved layout", || {
        store
            .load()
            .is_ok_and(|settings| layout_prefs(&settings) == changed)
    });

    // A new process reads the same values in Phase A.
    assert_eq!(read_startup_prefs_from(&store).layout, changed);
}

#[test]
fn flush_writes_a_layout_saved_just_before_quit() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = SettingsStore::with_base_path(dir.path().to_path_buf());
    let rt = runtime();
    let writer = settings_writer(&store, &dir, rt.handle(), Duration::from_secs(3600));
    let changed = LayoutPrefs {
        sidebar_collapsed: true,
        inspector_width: 420,
        console_drawer_height: 260,
    };
    writer.save_layout(changed);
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
    let rt = runtime();
    let writer = settings_writer(&store, &dir, rt.handle(), SHORT);
    writer.save_palette(vec!["route:settings".into()]);
    writer.save_palette(expected.clone());
    rt.block_on(writer.flush());
    assert_eq!(read_startup_prefs_from(&store).palette_recent, expected);
    assert!(std::fs::read_to_string(store.settings_path())
        .unwrap()
        .contains("future_key = true"));

    // An empty recency is written too.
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
    let writer = settings_writer(&store, &dir, rt.handle(), Duration::from_millis(20));
    // A drag resize: only where it ends is saved.
    for width in [1000, 1100, 1200] {
        writer.save_window_size(WindowSize { width, height: 700 });
    }
    let last = WindowSize {
        width: 1300,
        height: 750,
    };
    writer.save_window_size(last);
    wait_until("the saved window size", || {
        read_startup_prefs_from(&store).window_size == Some(last)
    });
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
    let writer = settings_writer(&store, &dir, rt.handle(), Duration::from_secs(3600));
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
}
