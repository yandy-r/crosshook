//! The installer run: prepare, take the prefix key, run the installer as a
//! supervised job, then build the reviewable result. An owned run
//! ([`InstallService::start_owned`]) binds its owner's slot to the job
//! before the installer spawns and keeps it until the completion was sent.

use std::path::PathBuf;

use crosshook_core::install::{
    finish_install, prepare_install, InstallGameError, InstallGameRequest, PreparedInstall,
};
use tokio::process::Command;
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

use super::{install_error, InstallCompletion, InstallService, INSTALL_GAME_JOB_KIND};
use crate::jobs::{
    create_log_file_in, require, slugify_target, JobContext, JobKey, JobSpec, LogDir, Outcome,
};
use crate::services::process::child::{run_child, ChildError, ChildOutput, LogFile};
use crate::services::process::owner::OwnerSlot;
use crate::services::process::priority::run_in_background;
use crate::services::process::run::start_run;
use crate::services::process::sweep::{child_was_stopped, sweep_after_cancel};
use crate::services::process::{
    conflict_as, prefix_job_key, remove_unused_log, JobOwner, ProcessRun, MSG_PREFIX_BUSY,
};
use crate::services::run_blocking;
use crate::{AppError, AppErrorKind};

/// Everything the job body needs, prepared off the async executor.
struct PreparedRun {
    command: Command,
    prefix_path: PathBuf,
    key: JobKey,
    log: LogFile,
}

impl InstallService {
    /// Starts the installer for `request` as an `install-game` job.
    ///
    /// Validation and prefix provisioning (`prepare_install`) and log-file
    /// creation fail synchronously; then the job takes the prefix's
    /// exclusivity key and runs `<proton> run <installer>` with its output in
    /// the log file. The run is returned once the installer was spawned. Its
    /// events are the installer's output lines as they are written, then its
    /// completion: the reviewable result after a successful exit, the core
    /// failure text (`Io`) after a non-zero exit, or `Cancelled` when the job
    /// was cancelled (app shutdown), which also ends the installer's process
    /// group and then sweeps every process still using the prefix.
    ///
    /// # Errors
    /// `Validation { field }` for an invalid request, `Io` when the prefix or
    /// the log file cannot be created or the installer cannot be spawned,
    /// `Conflict` when another operation already holds the prefix, and
    /// `Cancelled` when the job was cancelled before the spawn. The empty log
    /// of an attempt that never started is removed.
    pub async fn start(
        &self,
        request: InstallGameRequest,
    ) -> Result<ProcessRun<InstallCompletion>, AppError> {
        self.start_inner(request, None).await
    }

    /// Starts the installer for `request` as an `install-game` job owned by
    /// `owner`, so [`InstallService::cancel`] can end it.
    ///
    /// The owner's run slot is claimed before anything is prepared and held
    /// until the job's completion was sent: a second start of the same owner
    /// is refused while its run is prepared, runs, sweeps or builds its
    /// result. Other owners start independently, subject to the prefix key.
    /// A cancel that lands before the installer spawned ends the run without
    /// starting it (the provisioning may have completed); one that lands
    /// later is the cancellation [`InstallService::start`] describes, ended by
    /// the owner instead of app shutdown. The run and its events are those of
    /// [`InstallService::start`].
    ///
    /// # Errors
    /// Everything [`InstallService::start`] reports, plus `Conflict`
    /// ("another run is already active for this window") while `owner`'s
    /// previous run is still active. Nothing runs on any error, and the
    /// owner's slot is released with it.
    pub async fn start_owned(
        &self,
        owner: JobOwner,
        request: InstallGameRequest,
    ) -> Result<ProcessRun<InstallCompletion>, AppError> {
        // Before any preparation: a second start of a busy owner must not
        // provision a prefix or create a log before it is refused.
        let slot = self.active.claim(owner)?;
        self.start_inner(request, Some(slot)).await
    }

    /// [`InstallService::start`] without an owner, or
    /// [`InstallService::start_owned`] with its claimed `slot`.
    ///
    /// A failed preparation, a refused job (the prefix key is held) and a
    /// body that ended without spawning all release `slot`: it is dropped
    /// with this call's locals, with the job's body, or at the body's end.
    pub(super) async fn start_inner(
        &self,
        request: InstallGameRequest,
        slot: Option<OwnerSlot>,
    ) -> Result<ProcessRun<InstallCompletion>, AppError> {
        let log_dir = self.log_dir.clone();
        let prepare_request = request.clone();
        let PreparedRun {
            command,
            prefix_path,
            key,
            log,
        } = run_blocking(move || prepare_run(&prepare_request, &log_dir)).await?;
        let log_path = log.path.clone();

        let spec = JobSpec::new(INSTALL_GAME_JOB_KIND).with_key(key);
        let starting = start_run(&self.jobs, spec, move |ctx, completion, started| {
            run_installer(
                ctx,
                completion,
                started,
                InstallJob {
                    request,
                    command,
                    prefix_path,
                    log,
                    slot,
                },
            )
        });
        let run = match starting {
            Ok(starting) => starting.started().await,
            Err(error) => Err(conflict_as(error, MSG_PREFIX_BUSY)),
        };
        if run.is_err() {
            // Nothing ran: drop the empty log this attempt created.
            remove_unused_log(&log_path);
        }
        run
    }
}

/// Validates and provisions through core, derives the prefix key and creates
/// the run's log file.
fn prepare_run(request: &InstallGameRequest, log_dir: &LogDir) -> Result<PreparedRun, AppError> {
    let PreparedInstall {
        command,
        prefix_path,
    } = prepare_install(request).map_err(install_error)?;
    let (_, key) = prefix_job_key(&prefix_path.to_string_lossy())?;
    let (path, file) = create_log_file_in(
        require(log_dir)?,
        "install",
        &slugify_target(&request.profile_name, "install"),
    )?;
    Ok(PreparedRun {
        command,
        prefix_path,
        key,
        log: LogFile { path, file },
    })
}

/// The job body's inputs.
struct InstallJob {
    request: InstallGameRequest,
    command: Command,
    prefix_path: PathBuf,
    log: LogFile,
    /// The owner's claimed slot ([`InstallService::start_owned`]), or `None`
    /// for the unowned compatibility path ([`InstallService::start`]).
    slot: Option<OwnerSlot>,
}

/// The job body: runs the installer, then sends the completion.
///
/// An owned run binds its slot to the job before the installer spawns, so a
/// cancel that landed meanwhile (or an already-fired kill token) ends the job
/// without spawning anything, and the slot stays claimed until the completion
/// was sent: the owner cannot start a second run while this one drains its
/// log, sweeps the prefix or builds its result.
async fn run_installer(
    ctx: JobContext,
    completion: oneshot::Sender<InstallCompletion>,
    started: oneshot::Sender<()>,
    job: InstallJob,
) -> Outcome {
    let InstallJob {
        request,
        mut command,
        prefix_path,
        log,
        slot,
    } = job;
    // The reserved stop token: the owner's for an owned run, a fresh one for
    // the unowned path. Install has no stop API today, so neither fires;
    // owner cancellation and app shutdown use the job context's token.
    let kill = slot
        .as_ref()
        .map_or_else(CancellationToken::new, |slot| slot.kill_token().clone());
    if let Some(slot) = &slot {
        if slot.bind(ctx.id()) || kill.is_cancelled() {
            // Cancelled or stopped while the run was being prepared: spawn
            // nothing. `started` is dropped unsent, so `start` reports it.
            return Outcome::Cancelled;
        }
    }
    let log_path = log.path.clone();
    let sink_ctx = ctx.clone();
    // The installer's prefix must not compete with the UI's frames (YAN-3237).
    run_in_background(&mut command);
    let exit = run_child(
        &ctx,
        command,
        log,
        ChildOutput::LogFile,
        &kill,
        started,
        move |batch| sink_ctx.log_batch(batch),
    )
    .await;
    // A cancel that lands after a natural exit (during the final drain)
    // still asks for the sweep.
    if child_was_stopped(&exit) || (exit.is_ok() && (kill.is_cancelled() || ctx.is_cancelled())) {
        sweep_after_cancel(&ctx, prefix_path.clone()).await;
    }
    let result = match exit {
        // Nothing was spawned and `started` was not sent: the outcome
        // becomes the error of `start` itself, no completion is read.
        Err(ChildError::Cancelled) => return Outcome::Cancelled,
        Err(ChildError::Spawn(error)) => {
            return Outcome::Failed(failure(InstallGameError::InstallerSpawnFailed {
                message: error.to_string(),
            }));
        }
        Err(ChildError::Supervise(error)) => Err(failure(InstallGameError::InstallerSpawnFailed {
            message: error.to_string(),
        })),
        Ok(exit) if exit.was_cancelled() => Err(cancelled()),
        Ok(exit) if !exit.status().success() => {
            Err(failure(InstallGameError::InstallerExitedWithFailure {
                status: exit.status().code(),
            }))
        }
        Ok(_) => run_blocking(move || Ok(finish_install(&request, &prefix_path, &log_path))).await,
    };
    let outcome = finish(completion, result);
    // The slot outlives the completion: it is released with this return (and
    // with the early ones above), never before the job is done.
    drop(slot);
    outcome
}

/// Sends `result` as the completion and returns the matching job outcome.
fn finish(completion: oneshot::Sender<InstallCompletion>, result: InstallCompletion) -> Outcome {
    let outcome = match &result {
        Ok(_) => Outcome::Succeeded,
        Err(error) if error.kind() == AppErrorKind::Cancelled => Outcome::Cancelled,
        Err(error) => Outcome::Failed(error.clone()),
    };
    let _ = completion.send(result);
    outcome
}

/// The installer failure as an `Io` error carrying core's text.
fn failure(error: InstallGameError) -> AppError {
    AppError::new(AppErrorKind::Io, error.message())
}

/// The error for an installer ended by cancellation (app shutdown or the
/// owner).
fn cancelled() -> AppError {
    AppError::new(AppErrorKind::Cancelled, "The installer was cancelled.")
}
