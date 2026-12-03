//! Trainer entry point: Steam trainers run through the direct Proton builder.

use std::borrow::Cow;
use std::process::Stdio;

use crosshook_core::launch::script_runner::{
    build_proton_trainer_command, build_steam_trainer_command, steam_trainer_request,
};
use crosshook_core::launch::{
    LaunchRequest, SessionKind, METHOD_NATIVE, METHOD_PROTON_RUN, METHOD_STEAM_APPLAUNCH,
};

use super::{run_blocking, LaunchService, LaunchSession, LaunchStartError};
use crate::{AppError, AppErrorKind};

/// Whether a `steam_applaunch` request executes through the direct Proton
/// builder: a Steam trainer, natively and inside Flatpak (YAN-2842).
fn steam_runs_as_proton_run(request: &LaunchRequest, execution_method: &str) -> bool {
    request.resolved_method() == METHOD_STEAM_APPLAUNCH && execution_method == METHOD_PROTON_RUN
}

/// The request the session's process executes as, which its hooks share.
///
/// Called for every session kind; only a trainer can pair a `steam_applaunch`
/// request with a `proton_run` execution method, so games always borrow.
///
/// A Steam trainer runs as [`steam_trainer_request`], so its pre-launch and
/// post-exit hooks see the same `proton_run` environment as the trainer.
/// Every other session runs its own request.
pub(super) fn execution_request<'a>(
    request: &'a LaunchRequest,
    execution_method: &str,
) -> Cow<'a, LaunchRequest> {
    if steam_runs_as_proton_run(request, execution_method) {
        Cow::Owned(steam_trainer_request(request))
    } else {
        Cow::Borrowed(request)
    }
}

impl LaunchService {
    /// Starts a trainer and returns its session-scoped event stream.
    ///
    /// Steam trainers use the direct Proton builder on the Steam prefix, as
    /// `proton_run` trainers do, so the session's child is the trainer's own
    /// Proton (or gamescope) process on every build. Registration and atomic
    /// parent linking are shared with the game path in `run_session`.
    ///
    /// # Errors
    /// Returns validation, command construction or spawn failures.
    pub async fn start_trainer(
        &self,
        request: LaunchRequest,
    ) -> Result<LaunchSession, LaunchStartError> {
        let prepared = self.prepare(request, SessionKind::Trainer).await?;
        let (prepared, command) = run_blocking(move || {
            let command = match prepared.request.resolved_method() {
                METHOD_STEAM_APPLAUNCH => {
                    let mut command =
                        build_steam_trainer_command(&prepared.request, &prepared.log_path)
                            .map_err(|error| {
                                AppError::new(
                                    AppErrorKind::Io,
                                    format!("failed to build Steam trainer launch: {error}"),
                                )
                            })?;
                    command.stdout(Stdio::piped()).stderr(Stdio::piped());
                    command
                }
                METHOD_PROTON_RUN => {
                    let mut command =
                        build_proton_trainer_command(&prepared.request, &prepared.log_path)
                            .map_err(|error| {
                                AppError::new(
                                    AppErrorKind::Io,
                                    format!("failed to build Proton trainer launch: {error}"),
                                )
                            })?;
                    command.stdout(Stdio::piped()).stderr(Stdio::piped());
                    command
                }
                METHOD_NATIVE => {
                    return Err(AppError::new(
                        AppErrorKind::Io,
                        "native launch does not support trainer launch.",
                    ));
                }
                other => {
                    return Err(AppError::new(
                        AppErrorKind::Io,
                        format!("unsupported launch method: {other}"),
                    ));
                }
            };
            Ok((prepared, command))
        })
        .await?;
        self.run_session(prepared, command).await
    }
}
