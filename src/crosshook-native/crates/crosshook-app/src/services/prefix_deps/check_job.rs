//! The supervised `list-installed` check (YAN-2832).
//!
//! The check runs as an unkeyed `prefix-deps-check` job, so app shutdown
//! cancels it and waits for it like every other job. It holds no prefix key:
//! it never mutates the prefix and must not block installs or recoveries.
//!
//! Its process group is killed on timeout or cancel, but that cannot reach
//! everything it started: Wine processes (wineserver, `wineboot`, a stuck
//! `control.exe` prompt) `setsid()` out of the group, and under Flatpak the
//! group only holds the sandbox-side `flatpak-spawn`; killing it makes the
//! session helper send `SIGINT` to the host winetricks, which a hung script
//! can outlive. So each check exports a fresh scope marker to every process
//! it starts, and after a timeout, cancel or signal death the job sweeps
//! exactly the processes that carry it (on the host under Flatpak). Unlike
//! the jobs' prefix sweep, this never signals another process on the prefix,
//! such as a running game or an install, and while one exists it spares the
//! check's own wineserver and Wine services, which that process may share.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crosshook_core::prefix_deps::runner::{check_installed, CheckRequest};
use crosshook_core::prefix_deps::PrefixDepsError;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::messages::deps_error;
use super::tools::ResolvedTool;
use super::{PrefixDepsService, PREFIX_DEPS_CHECK_JOB_KIND};
use crate::jobs::{sweep_scope_until_clear, JobSpec, PrefixSweep};
use crate::services::process::sweep::SWEEP_GRACE;
use crate::AppError;

/// Ends the processes of one scoped check (`prefix`, `scope`). Blocking.
pub(crate) type ScopeSweep = Arc<dyn Fn(&Path, &str) -> PrefixSweep + Send + Sync>;

/// The production [`ScopeSweep`]: [`sweep_scope_until_clear`] with
/// [`SWEEP_GRACE`].
pub(crate) fn default_scope_sweep() -> ScopeSweep {
    Arc::new(|prefix, scope| sweep_scope_until_clear(prefix, scope, SWEEP_GRACE))
}

impl PrefixDepsService {
    /// Runs `list-installed` with `tool` on `prefix_path` in a supervised
    /// `prefix-deps-check` job and returns the installed packages.
    ///
    /// # Errors
    /// The check's own failure (see [`deps_error`]), and `Cancelled` when app
    /// shutdown cancelled the check.
    pub(super) async fn run_supervised_check(
        &self,
        tool: ResolvedTool,
        prefix_path: String,
    ) -> Result<Vec<String>, AppError> {
        let scope = Uuid::new_v4().simple().to_string();
        let request = CheckRequest {
            binary_path: tool.binary_path,
            prefix_path,
            tool: tool.tool,
            steam_app_id: tool.steam_app_id,
            proton_path: tool.proton_path,
            scope: Some(scope.clone()),
            timeout: self.check_timeout,
        };
        let sweep = Arc::clone(&self.scope_sweep);
        self.run_as_job(JobSpec::new(PREFIX_DEPS_CHECK_JOB_KIND), move |cancel| {
            supervised_check(request, scope, cancel, sweep)
        })
        .await?
    }
}

/// Runs `request` until it ends or `cancel` fires, then sweeps its scope when
/// it did not exit on its own.
pub(super) async fn supervised_check(
    request: CheckRequest,
    scope: String,
    cancel: CancellationToken,
    sweep: ScopeSweep,
) -> Result<Vec<String>, AppError> {
    let prefix = PathBuf::from(&request.prefix_path);
    // Dropping the check future on cancel kills its process group.
    // A check that finished in the same poll as the cancel keeps its result.
    let result = tokio::select! {
        biased;
        result = check_installed(request) => Some(result),
        () = cancel.cancelled() => None,
    };
    if left_processes_behind(result.as_ref()) {
        end_check_scope(prefix, scope, sweep).await;
    }
    if let Some(Err(PrefixDepsError::ProcessFailed {
        exit_code, stderr, ..
    })) = &result
    {
        // The user sees only the exit code and a fixed hint; the sanitized
        // output goes to the log.
        tracing::warn!(?exit_code, output = %stderr, "prefix dependency check failed");
    }
    match result {
        Some(result) => result.map_err(|error| deps_error("prefix_path", error)),
        None => Err(AppError::cancelled()),
    }
}

/// Whether the check may have left processes running: it was cancelled,
/// timed out, or its tool did not exit normally (killed by a signal, or its
/// wait failed). A signal death shows as no exit code natively and as
/// `128 + signal` under Flatpak (`flatpak-spawn` reports the host child's
/// signal that way). A tool that exited by itself waited for its own
/// children, and a lingering wineserver is left to save the registry and
/// exit.
pub(super) fn left_processes_behind(result: Option<&Result<Vec<String>, PrefixDepsError>>) -> bool {
    matches!(
        result,
        None | Some(Err(PrefixDepsError::Timeout { .. }
            | PrefixDepsError::ProcessFailed {
                // `128 + signal`.
                exit_code: None | Some(129..=192),
                ..
            }))
    )
}

/// Runs `sweep` for the check's scope on the blocking pool and logs what it
/// could not end.
async fn end_check_scope(prefix: PathBuf, scope: String, sweep: ScopeSweep) {
    let outcome = tokio::task::spawn_blocking(move || sweep(&prefix, &scope))
        .await
        .unwrap_or_else(|error| {
            tracing::warn!(%error, "prefix check sweep task failed");
            PrefixSweep::Incomplete { survivors: 0 }
        });
    match outcome {
        PrefixSweep::Clear => tracing::info!("prefix check: leftover processes ended"),
        PrefixSweep::Incomplete { survivors } => tracing::warn!(
            survivors,
            "prefix check: could not end every process the check started"
        ),
    }
}
