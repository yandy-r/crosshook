use crosshook_app::bootstrap::BootstrapError;
use crosshook_app::presenter::display_path_tilde;
use std::time::Duration;
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

/// Upper bound on how long the fatal dialog may keep a window-less process alive.
const DIALOG_WATCHDOG: Duration = Duration::from_secs(5 * 60);

/// Process exit status after a fatal startup error, however the dialog ends.
const FATAL_EXIT_CODE: i32 = 1;

/// Displays a native error without creating a webview; always exits unsuccessfully.
pub(crate) fn show_and_exit(mut context: tauri::Context<tauri::Wry>, error: BootstrapError) -> ! {
    tracing::error!(%error, "CrossHook startup failed");
    eprintln!("CrossHook could not start: {error}");
    let mut message = error.user_message();
    if let Some(dirs) = crosshook_core::platform::base_dirs() {
        message.push_str("\n\nData directory: ");
        message.push_str(&display_path_tilde(
            &dirs.data_local_dir().join("crosshook").to_string_lossy(),
        ));
    }
    if let Ok(path) = crosshook_core::logging::log_file_path() {
        if path.is_file() {
            message.push_str("\nSee the log at ");
            message.push_str(&display_path_tilde(&path.to_string_lossy()));
        }
    }
    context.config_mut().app.windows.clear();
    // The dialog callback may never fire (the rfd GTK backend runs its own
    // thread), which would leave this window-less process running forever.
    // The watchdog guarantees the documented exit code 1 after five minutes.
    std::thread::spawn(|| {
        std::thread::sleep(DIALOG_WATCHDOG); // allow: startup-path bounded fatal-dialog watchdog, no runtime
        eprintln!("CrossHook: startup error dialog timed out; exiting");
        std::process::exit(FATAL_EXIT_CODE);
    });
    // Pinned Tao calls expect() when GTK cannot initialize (for example without
    // a display). Catch that build panic too, so the fallback still exits 1.
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        tauri::Builder::default()
            .plugin(tauri_plugin_dialog::init())
            .setup(move |app| {
                let handle = app.handle().clone();
                app.dialog()
                    .message(message)
                    .kind(MessageDialogKind::Error)
                    .title("CrossHook could not start")
                    .show(move |_| handle.exit(FATAL_EXIT_CODE));
                Ok(())
            })
            .build(context)
    }));
    match result {
        Ok(Ok(app)) => std::process::exit(run_dialog_app(app)),
        Ok(Err(fallback_error)) => {
            eprintln!("CrossHook: could not display startup error: {fallback_error}");
        }
        Err(_) => eprintln!("CrossHook: could not initialize the startup error dialog"),
    }
    std::process::exit(FATAL_EXIT_CODE);
}

/// Runs the dialog app's event loop to completion and returns the exit code
/// for the process.
///
/// Not `App::run`: Tauri maps `AppHandle::exit(1)` to a plain
/// `ControlFlow::Exit`, so `run` ends the process with status 0. The runtime's
/// own code is ignored here because a fatal startup error always exits 1.
fn run_dialog_app<R: tauri::Runtime>(app: tauri::App<R>) -> i32 {
    app.run_return(|_, _| {});
    FATAL_EXIT_CODE
}

#[cfg(test)]
mod tests {
    use super::*;
    use tauri::test::{mock_builder, mock_context, noop_assets};

    #[test]
    fn dialog_app_exits_with_fatal_code_when_its_event_loop_ends() {
        let app = mock_builder()
            .setup(|app| {
                // Stand-in for dismissing the dialog: the event loop ends with
                // the runtime's own exit code (0 on Wry and on the mock runtime).
                let window =
                    tauri::WebviewWindowBuilder::new(app, "dialog", Default::default()).build()?;
                window.close()?;
                Ok(())
            })
            .build(mock_context(noop_assets()))
            .expect("mock app builds");

        assert_eq!(run_dialog_app(app), FATAL_EXIT_CODE);
    }
}
