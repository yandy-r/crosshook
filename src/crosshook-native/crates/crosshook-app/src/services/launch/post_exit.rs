//! A session's post-exit hooks, owned by whoever ends the session.
//!
//! The finalizer runs them when the session's child was the game itself, and
//! hands them to the Steam game watch when the child was only the Steam
//! launch helper. Running consumes the value, so hooks run at most once.

use crosshook_core::launch::{run_post_exit_hooks, LaunchHookExecutionContext};
use crosshook_core::profile::LaunchHook;
use tokio::runtime::Handle;

use super::run_blocking;

/// The profile's post-exit hooks and the environment they run in.
#[derive(Debug, Default)]
pub(super) struct PostExitHooks {
    pub hooks: Vec<LaunchHook>,
    pub context: LaunchHookExecutionContext,
}

impl PostExitHooks {
    /// Runs the hooks on the blocking pool and waits for them. Fail-open:
    /// problems are logged.
    pub(super) async fn run(self) {
        let joined = run_blocking(move || {
            self.run_and_log();
            Ok(())
        })
        .await;
        if let Err(error) = joined {
            tracing::warn!(%error, "post-exit launch hooks failed");
        }
    }

    /// Starts the hooks without waiting, for `Drop`. Does nothing outside a
    /// Tokio runtime.
    pub(super) fn run_detached(self) {
        let Ok(handle) = Handle::try_current() else {
            return;
        };
        handle.spawn_blocking(move || self.run_and_log());
    }

    fn run_and_log(&self) {
        for warning in run_post_exit_hooks(&self.hooks, &self.context) {
            tracing::warn!(
                hook_id = warning.hook_id.as_deref().unwrap_or(""),
                code = warning.code.as_deref().unwrap_or(""),
                message = %warning.message,
                "post-exit launch hook warning"
            );
        }
    }
}
