//! The tokio runtime shared by `crosshook-app` and gpui, and the guard that
//! keeps core work off gpui's foreground thread.

use std::sync::OnceLock;
use std::thread::ThreadId;

static UI_THREAD: OnceLock<ThreadId> = OnceLock::new();

/// Records the calling thread as gpui's foreground thread. Call on the main
/// thread before `Application::run`.
pub fn mark_ui_thread() {
    let _ = UI_THREAD.set(std::thread::current().id());
}

/// Panics when called on gpui's foreground thread. Every `crosshook-app` or
/// `crosshook-core` call in `bridge` starts with it.
pub fn assert_off_ui_thread() {
    if let Some(ui) = UI_THREAD.get() {
        assert_ne!(
            *ui,
            std::thread::current().id(),
            "crosshook-app/crosshook-core called on the gpui foreground thread"
        );
    }
}

/// Builds the runtime `App::bootstrap` borrows. Two workers keep the second
/// executor's footprint small, as gpui_tokio's own default does.
pub(super) fn build() -> std::io::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("crosshook-ui-tokio")
        .enable_all()
        .build()
}
