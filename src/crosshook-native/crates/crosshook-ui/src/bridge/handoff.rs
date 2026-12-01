//! "Open in Classic UI": hands the single instance to the Classic binary and exits.
//!
//! Classic (`crosshook-native`) is started from the directory this binary runs from (`/app/bin`
//! in the Flatpak, the cargo target directory in development), never looked up on `PATH`. It is
//! an in-sandbox subprocess, so the ADR-0001 host gateway does not apply. The loader variables
//! this process changed for its own renderer get the user's values back (or are removed), so
//! Classic's WebKitGTK picks its GPU the usual way.

use std::path::{Path, PathBuf};
use std::process::Command;

use crosshook_app::instance_lock::HandoffError;

use super::gpui_tokio::Tokio;
use super::renderer_policy::inherited_env_restore;
use super::runtime;
use super::session::Session;
use crate::platform::renderer::{FALLBACK_ATTEMPT_ENV, FALLBACK_REASON_ENV};

/// File name of the Classic binary.
pub const CLASSIC_BINARY: &str = "crosshook-native";

/// The Classic binary next to `exe`, if it exists. Blocking stat: called only from the tokio
/// task in [`open_classic`].
#[allow(clippy::disallowed_methods)]
fn classic_binary(exe: &Path) -> Option<PathBuf> {
    let path = exe.with_file_name(CLASSIC_BINARY);
    path.is_file().then_some(path)
}

/// Starts the handoff. On success gpui quits (the usual bounded shutdown follows and the lock
/// passes to Classic when this process exits); on failure `on_error` gets a message to show and
/// the native UI keeps running with the lock.
pub fn open_classic(
    session: &Session,
    cx: &mut gpui::App,
    on_error: impl FnOnce(String, &mut gpui::App) + 'static,
) {
    let app = session.app().clone();
    let plan = session.plan().clone();
    let task = Tokio::spawn(cx, async move {
        runtime::assert_off_ui_thread();
        let exe = std::env::current_exe().map_err(|error| {
            tracing::warn!(%error, "current executable unknown; cannot find Classic");
            "CrossHook could not find its own location.".to_owned()
        })?;
        let classic = classic_binary(&exe).ok_or_else(|| {
            tracing::warn!(dir = ?exe.parent(), "Classic binary not found next to crosshook-ui");
            "The Classic UI is not installed next to the native preview.".to_owned()
        })?;
        let mut command = Command::new(classic);
        command
            .env_remove(FALLBACK_ATTEMPT_ENV)
            .env_remove(FALLBACK_REASON_ENV);
        inherited_env_restore(&plan).apply_std(&mut command);
        match app.instance().release_and_handoff(command).await {
            Ok(child) => {
                tracing::info!(pid = child.id(), "handed the instance to Classic; exiting");
                Ok(())
            }
            Err(HandoffError::AlreadyPending) => Ok(()),
            Err(error) => {
                tracing::warn!(%error, "handoff to Classic failed");
                Err(match error {
                    HandoffError::NotHeld => {
                        "Another CrossHook owns this session, so Classic cannot take over."
                            .to_owned()
                    }
                    _ => "The Classic UI could not be started.".to_owned(),
                })
            }
        }
    });
    cx.spawn(async move |cx| {
        let result = task
            .await
            .unwrap_or_else(|_| Err("The Classic UI could not be started.".to_owned()));
        cx.update(|cx| match result {
            Ok(()) => cx.quit(),
            Err(message) => on_error(message, cx),
        });
    })
    .detach();
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)] // test fixtures, never on a UI thread
mod tests {
    use super::*;

    #[test]
    fn classic_is_found_only_next_to_the_executable() {
        let dir = tempfile::tempdir().expect("tempdir");
        let exe = dir.path().join("crosshook-ui");
        assert_eq!(classic_binary(&exe), None);
        std::fs::write(dir.path().join(CLASSIC_BINARY), b"").expect("write");
        assert_eq!(classic_binary(&exe), Some(dir.path().join(CLASSIC_BINARY)));
    }
}
