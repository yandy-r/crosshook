//! Install-game: request validation, the default prefix path and the
//! installer run.
//!
//! [`InstallService::start`] validates and provisions through core
//! (`prepare_install`), then runs the lifecycle-bound installer command as a
//! supervised `install-game` job that holds the prefix's exclusivity key
//! (D5). The job's events carry the installer's output as it is written
//! (tailed from the log file), then its completion: the reviewable
//! [`InstallGameResult`] or the failure text; app shutdown ends the
//! installer (D3).
//!
//! [`InstallService::start_owned`] runs the same job on behalf of an owner
//! (the native UI's window), so [`InstallService::cancel`] can end it:
//! politely (`SIGTERM`, then `SIGKILL` after the grace period), followed by
//! a sweep of every process still using the prefix. An owner holds one run
//! slot from before the preparation until the job's completion, so a second
//! start of the same owner is refused while its run is active; other owners
//! run independently, subject to the prefix key. Classic's `install_game`
//! command keeps the unowned [`InstallService::start`] (it has no cancel
//! IPC) and drains the same stream.

mod start;

use crosshook_core::install::{
    resolve_default_prefix_path, validate_install_request, InstallGameError, InstallGameRequest,
    InstallGameResult, InstallGameValidationError,
};

use super::process::owner::ActiveJobs;
use super::process::{JobOwner, RunEvent};
use super::run_blocking;
use crate::jobs::{JobRegistry, LogDir};
use crate::{AppError, AppErrorKind};

/// Text of the error when the install job ended without a completion.
const MSG_INSTALL_INTERRUPTED: &str = "the installer run ended before reporting a result";

/// Registry kind for installer jobs.
pub const INSTALL_GAME_JOB_KIND: &str = "install-game";

/// What an install run completes with: the reviewable result after a
/// successful installer, or the error that ended it (the core failure text
/// as `Io`, or `Cancelled` when the job was cancelled by shutdown or by the
/// owner). `None` is delivered when the job ended before it could report.
pub type InstallCompletion = Result<InstallGameResult, AppError>;

/// Toolkit-independent install-game operations.
#[derive(Clone)]
pub struct InstallService {
    jobs: JobRegistry,
    log_dir: LogDir,
    /// The run slot of each owner with an active owned run
    /// ([`InstallService::start_owned`], [`InstallService::cancel`]).
    active: ActiveJobs,
}

impl InstallService {
    /// Builds the service over the shared job registry; installer logs are
    /// created in `log_dir` (the private directory resolved at bootstrap).
    pub fn new(jobs: JobRegistry, log_dir: LogDir) -> Self {
        Self {
            jobs,
            log_dir,
            active: ActiveJobs::default(),
        }
    }

    #[cfg(test)]
    /// The job registry the service's jobs run on.
    pub(crate) fn jobs(&self) -> &JobRegistry {
        &self.jobs
    }

    /// The default prefix path for `profile_name`
    /// (`<prefix root>/<slugified name>`).
    ///
    /// # Errors
    /// `Validation { field: "profile_name" }` for an empty or invalid name;
    /// `Unavailable` when the prefix root cannot be resolved.
    pub async fn default_prefix_path(&self, profile_name: String) -> Result<String, AppError> {
        run_blocking(move || {
            resolve_default_prefix_path(&profile_name)
                .map(|path| path.to_string_lossy().into_owned())
                .map_err(install_error)
        })
        .await
    }

    /// Runs the installer as a supervised job and waits for its result.
    ///
    /// The run's events are the installer's output lines (see
    /// [`InstallService::start`]); callers that only need the outcome use
    /// this instead of draining them.
    ///
    /// # Errors
    /// Everything [`InstallService::start`] reports, the failure text of a
    /// failed installer, and an `Internal` error when the job ended without a
    /// completion.
    pub async fn run_to_completion(
        &self,
        request: InstallGameRequest,
    ) -> Result<InstallGameResult, AppError> {
        let mut run = self.start(request).await?;
        while let Some(event) = run.next().await {
            if let RunEvent::Finished(completion) = event {
                return completion.unwrap_or_else(|| Err(interrupted()));
            }
        }
        Err(interrupted())
    }

    /// Cancels `owner`'s active install ([`InstallService::start_owned`]):
    /// `SIGTERM` to its process group, `SIGKILL` after the grace period, then
    /// (inside the job) a sweep of every process still using the resolved
    /// prefix. An install still being prepared ends without starting the
    /// installer; provisioning may have completed, and a newly created prefix
    /// is kept rather than rolled back.
    ///
    /// Returns `false` when `owner` has no active install; no other job is
    /// touched.
    pub fn cancel(&self, owner: &JobOwner) -> bool {
        self.active.cancel(owner, &self.jobs)
    }

    /// Validates `request` without provisioning anything.
    ///
    /// # Errors
    /// `Validation { field }` naming the first invalid input, with core's
    /// message.
    pub async fn validate(&self, request: InstallGameRequest) -> Result<(), AppError> {
        run_blocking(move || validate_install_request(&request).map_err(validation_error)).await
    }
}

static_assertions::assert_impl_all!(InstallService: Send, Sync);

fn interrupted() -> AppError {
    AppError::new(AppErrorKind::Internal, MSG_INSTALL_INTERRUPTED)
}

/// Maps a core install error to an [`AppError`] carrying core's message.
fn install_error(error: InstallGameError) -> AppError {
    let message = error.message();
    match error {
        InstallGameError::Validation(validation) => validation_error(validation),
        InstallGameError::PrefixPathExistsAsFile { .. } => {
            AppError::validation("prefix_path", message)
        }
        InstallGameError::HomeDirectoryUnavailable => {
            AppError::new(AppErrorKind::Unavailable, message)
        }
        InstallGameError::PrefixCreationFailed { .. }
        | InstallGameError::InstallerSpawnFailed { .. }
        | InstallGameError::InstallerExitedWithFailure { .. } => {
            AppError::new(AppErrorKind::Io, message)
        }
    }
}

/// Maps a core validation error to `Validation { field }` with its message.
fn validation_error(error: InstallGameValidationError) -> AppError {
    AppError::validation(validation_field(&error), error.message())
}

/// The request field a validation error is about.
fn validation_field(error: &InstallGameValidationError) -> &'static str {
    use InstallGameValidationError as E;
    match error {
        E::ProfileNameRequired | E::ProfileNameInvalid => "profile_name",
        E::InstallerPathRequired
        | E::InstallerPathNotAbsolute
        | E::InstallerPathMissing
        | E::InstallerPathNotFile
        | E::InstallerPathNotWindowsExecutable => "installer_path",
        E::TrainerPathMissing | E::TrainerPathNotFile => "trainer_path",
        E::ProtonPathRequired
        | E::ProtonPathNotAbsolute
        | E::ProtonPathMissing
        | E::ProtonPathNotExecutable => "proton_path",
        E::PrefixPathRequired
        | E::PrefixPathNotAbsolute
        | E::PrefixPathMissing
        | E::PrefixPathNotDirectory => "prefix_path",
        E::InstalledGameExecutablePathMissing | E::InstalledGameExecutablePathNotFile => {
            "installed_game_executable_path"
        }
        E::CustomCoverArtPathMissing | E::CustomCoverArtPathNotFile => "custom_cover_art_path",
        E::CustomPortraitArtPathMissing | E::CustomPortraitArtPathNotFile => {
            "custom_portrait_art_path"
        }
        E::CustomBackgroundArtPathMissing | E::CustomBackgroundArtPathNotFile => {
            "custom_background_art_path"
        }
    }
}

#[cfg(test)]
mod tests;
