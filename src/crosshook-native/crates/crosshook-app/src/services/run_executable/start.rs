//! `RunExecutableService::start`: prepare off the executor, then one
//! supervised job keyed on the resolved prefix that runs the executable,
//! sweeps the prefix after a cancel or stop, and removes a throwaway prefix
//! before completing once no process uses it.

use std::path::{Path, PathBuf};

use crosshook_core::run_executable::{
    adhoc_prefix_root, prepare_run_executable, validate_run_executable_request,
    PreparedRunExecutable, RunExecutableError, RunExecutableRequest, RunExecutableResult,
    RunExecutableValidationError,
};

use super::cleanup::CleanupOutcome;
use super::types::{RunCompletion, RunExecutableResponse, RunExecutableStartError};
use super::{CleanupFn, RunExecutableService, SweepFn, RUN_EXECUTABLE_JOB_KIND};
use crate::jobs::{
    create_log_file_in, require, slugify_target, JobContext, JobKey, JobSpec, LogDir, PrefixSweep,
};
use crate::services::process::child::LogFile;
use crate::services::process::owned::{start_owned, FailureText, OwnedRun};
use crate::services::process::sweep::{log_survivors, sweep_prefix_using};
use crate::services::process::{prefix_job_key, JobOwner, ProcessRun};
use crate::services::run_blocking;
use crate::{AppError, AppErrorKind};

/// Text of the successful launch result (unchanged wire text).
const MSG_LAUNCHED: &str = "Executable launched.";

/// Length of the per-run throwaway directory suffix (hex digits of a v4
/// UUID).
const RUN_SUFFIX_LEN: usize = 12;

/// The runner's failure texts (core's wording).
const RUNNER_TEXT: FailureText = FailureText {
    launch: |message| RunExecutableError::RunnerSpawnFailed { message }.message(),
    exited: |status| RunExecutableError::RunnerExitedWithFailure { status }.message(),
};

/// Console line when a throwaway prefix is kept because processes survived
/// the sweep (no path: the line reaches the UI).
const MSG_PREFIX_KEPT: &str =
    "The temporary prefix was not cleaned up because processes still use it.";

/// Console line when removing a throwaway prefix failed.
const MSG_PREFIX_NOT_REMOVED: &str =
    "The temporary prefix could not be removed; you can delete it manually.";

/// Where a run's prefix lives and whether the job must delete it.
#[derive(Clone)]
struct RunPrefix {
    /// The resolved prefix (as handed to Proton).
    path: PathBuf,
    /// `Some(root)` for a throwaway prefix created under `root`; `None` for a
    /// prefix the user chose, which is never deleted.
    throwaway_root: Option<PathBuf>,
    /// The service's throwaway-prefix removal.
    cleanup: CleanupFn,
    /// The service's prefix sweep.
    sweep: SweepFn,
}

impl RunPrefix {
    /// Removes a throwaway prefix (blocking); a user prefix is left alone.
    fn cleanup_blocking(&self) -> Option<CleanupOutcome> {
        let root = self.throwaway_root.as_ref()?;
        let outcome = (self.cleanup)(&self.path, root);
        tracing::debug!(?outcome, prefix = %self.path.display(), "throwaway prefix cleanup");
        Some(outcome)
    }

    /// [`Self::cleanup_blocking`] on the blocking pool.
    async fn cleanup(&self) -> Option<CleanupOutcome> {
        self.throwaway_root.as_ref()?;
        let prefix = self.clone();
        match tokio::task::spawn_blocking(move || prefix.cleanup_blocking()).await {
            Ok(outcome) => outcome,
            Err(error) => {
                tracing::warn!(%error, "throwaway prefix cleanup task failed");
                Some(CleanupOutcome::Failed)
            }
        }
    }

    /// After the child: a cancel or stop sweeps the Wine processes that left
    /// the group (wineserver, the executable, Wine services). A throwaway
    /// prefix is always swept, then removed only when nothing survived;
    /// otherwise it is kept and the console says so.
    async fn finish(self, ctx: JobContext, stopped: bool) {
        let throwaway = self.throwaway_root.is_some();
        if !stopped && !throwaway {
            return;
        }
        let sweep = self.sweep.clone();
        let swept = sweep_prefix_using(self.path.clone(), move |prefix| sweep(prefix)).await;
        log_survivors(&ctx, swept);
        if !throwaway {
            return;
        }
        if matches!(swept, PrefixSweep::Incomplete { .. }) {
            tracing::warn!(prefix = %self.path.display(), "throwaway prefix kept: processes still use it");
            ctx.log(vec![MSG_PREFIX_KEPT.to_string()]);
            return;
        }
        if self.cleanup().await == Some(CleanupOutcome::Failed) {
            ctx.log(vec![MSG_PREFIX_NOT_REMOVED.to_string()]);
        }
    }
}

impl RunExecutableService {
    /// Validates `request`, resolves and provisions its prefix (a unique
    /// throwaway prefix when `prefix_path` is empty), then runs the
    /// executable as a job holding the resolved prefix's key and owned by
    /// `owner` (for [`Self::cancel`] and [`Self::stop`]).
    ///
    /// Returns once the executable was spawned: the response carries the log
    /// path, the resolved prefix and the run id; the run streams the log,
    /// then finishes with the exit code or terminating signal. A throwaway
    /// prefix is swept and then removed before the completion is sent,
    /// whichever way the run ended, unless processes survived the sweep:
    /// it is then kept and the log says so.
    ///
    /// # Errors
    /// Nothing runs on any error, and a throwaway prefix created by this
    /// attempt is removed:
    /// - `Failed(Conflict)` ("another run is already active for this
    ///   window") while `owner`'s previous run is still active.
    /// - `Validation(variant)` for an invalid request.
    /// - `Failed(Conflict)` ("another operation is already running for this
    ///   prefix") when another job holds the prefix.
    /// - `Failed(Io)` when the executable cannot be spawned (core's launch
    ///   text), `Failed(Cancelled)` when `owner` cancelled or stopped before
    ///   it started, and `Failed(_)` when the prefix or log cannot be created
    ///   or no runtime is available.
    pub async fn start(
        &self,
        owner: JobOwner,
        request: RunExecutableRequest,
    ) -> Result<(RunExecutableResponse, ProcessRun<RunCompletion>), RunExecutableStartError> {
        let slot = self.active.claim(owner)?;
        let log_dir = self.log_dir.clone();
        let adhoc_root = self.adhoc_root.clone();
        let seams = (self.cleanup.clone(), self.sweep.clone());
        let (key, prefix, run) =
            run_blocking(move || Ok(prepare(&request, adhoc_root, &log_dir, seams)))
                .await
                .map_err(RunExecutableStartError::Failed)??;
        let log_path = run.log.path.display().to_string();
        let resolved_prefix_path = prefix.path.display().to_string();
        let spec = JobSpec::new(RUN_EXECUTABLE_JOB_KIND).with_key(key);
        let job_prefix = prefix.clone();
        let run = match start_owned(&self.jobs, spec, slot, run, move |ctx, stopped| {
            job_prefix.finish(ctx, stopped)
        })
        .await
        {
            Ok(run) => run,
            Err(error) => {
                // A refused start never ran the body; the unique throwaway
                // prefix of this attempt belongs to no other run.
                prefix.cleanup().await;
                return Err(error.into());
            }
        };
        let response = RunExecutableResponse {
            result: RunExecutableResult {
                succeeded: true,
                message: MSG_LAUNCHED.to_string(),
                helper_log_path: log_path,
                resolved_prefix_path,
            },
            run_id: run.run_id().to_string(),
        };
        Ok((response, run))
    }
}

/// Validates, resolves and provisions the prefix, takes its key, builds the
/// command and creates the owner-only log file. A throwaway prefix created
/// here is removed again when a later step fails.
fn prepare(
    request: &RunExecutableRequest,
    adhoc_root: Option<PathBuf>,
    log_dir: &LogDir,
    (cleanup, sweep): (CleanupFn, SweepFn),
) -> Result<(JobKey, RunPrefix, OwnedRun), RunExecutableStartError> {
    validate_run_executable_request(request)?;
    let adhoc_root = if request.prefix_path.trim().is_empty() {
        let root = adhoc_root
            .map_or_else(adhoc_prefix_root, Ok)
            .map_err(core_error)?;
        // Resolve the trusted namespace once, before provisioning its child.
        // Launch, sweep and cleanup then use the same path even when the
        // configured data directory is an alias.
        std::fs::create_dir_all(&root)
            .and_then(|()| root.canonicalize())
            .map_err(|error| {
                tracing::warn!(kind = ?error.kind(), "failed to prepare the temporary prefix directory");
                AppError::new(AppErrorKind::Io, "failed to prepare the temporary prefix directory")
            })?
    } else {
        // An explicit prefix never touches the throwaway namespace.
        PathBuf::new()
    };
    let PreparedRunExecutable {
        command,
        prefix_path,
        is_throwaway,
    } = prepare_run_executable(request, &adhoc_root, &run_suffix()).map_err(core_error)?;
    let prefix = RunPrefix {
        path: prefix_path,
        throwaway_root: is_throwaway.then_some(adhoc_root),
        cleanup,
        sweep,
    };
    match key_and_log(request, &prefix, log_dir) {
        Ok((key, log)) => Ok((
            key,
            prefix,
            OwnedRun {
                command,
                log,
                text: RUNNER_TEXT,
            },
        )),
        Err(error) => {
            // Nothing ran on the fresh prefix: no sweep is needed.
            prefix.cleanup_blocking();
            Err(error)
        }
    }
}

/// The resolved prefix's exclusivity key and the run's log file.
///
/// The prefix was just provisioned, so resolving it only fails when it
/// vanished or became unreadable meanwhile: an explicit prefix then reports
/// [`RunExecutableValidationError::PrefixPathMissing`] on its field, a
/// throwaway prefix (no user field) an `Io` failure.
fn key_and_log(
    request: &RunExecutableRequest,
    prefix: &RunPrefix,
    log_dir: &LogDir,
) -> Result<(JobKey, LogFile), RunExecutableStartError> {
    let (_, key) = prefix_job_key(&prefix.path.to_string_lossy()).map_err(|error| {
        if prefix.throwaway_root.is_some() {
            RunExecutableStartError::Failed(AppError::new(AppErrorKind::Io, error.message()))
        } else {
            RunExecutableStartError::Validation(RunExecutableValidationError::PrefixPathMissing)
        }
    })?;
    let stem = Path::new(request.executable_path.trim())
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("");
    let slug = slugify_target(stem, "run-executable");
    let dir = require(log_dir).map_err(RunExecutableStartError::Failed)?;
    let (path, file) = create_log_file_in(dir, "run-executable", &slug).map_err(|error| {
        AppError::new(
            AppErrorKind::Io,
            format!(
                "failed to create the run-executable log: {}",
                error.message()
            ),
        )
    })?;
    Ok((key, LogFile { path, file }))
}

/// A fresh per-run suffix for a throwaway prefix directory.
fn run_suffix() -> String {
    let mut suffix = uuid::Uuid::new_v4().simple().to_string();
    suffix.truncate(RUN_SUFFIX_LEN);
    suffix
}

fn core_error(error: RunExecutableError) -> RunExecutableStartError {
    let kind = match &error {
        RunExecutableError::Validation(validation) => {
            return RunExecutableStartError::Validation(validation.clone());
        }
        RunExecutableError::PrefixCreationFailed { .. } => AppErrorKind::Io,
        RunExecutableError::HomeDirectoryUnavailable => AppErrorKind::Unavailable,
        RunExecutableError::RunnerSpawnFailed { .. }
        | RunExecutableError::RunnerWaitFailed { .. }
        | RunExecutableError::RunnerExitedWithFailure { .. } => AppErrorKind::Internal,
    };
    RunExecutableStartError::Failed(AppError::new(kind, error.message()))
}
