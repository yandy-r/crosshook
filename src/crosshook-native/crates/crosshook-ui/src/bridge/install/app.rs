//! The production [`RunExecutablePort`] over `RunExecutableService`, Steam
//! discovery and core's launch-preview builder.

use std::sync::atomic::{AtomicU64, Ordering};

use crosshook_app::bootstrap::BootstrappedApp;
use crosshook_app::services::{JobOwner, RunEvent, RunExecutableStartError as ServiceStartError};
use crosshook_app::AppError;
use crosshook_core::launch::{build_launch_preview, LaunchRequest, RuntimeLaunchConfig};
use crosshook_core::settings::UmuPreference;
use crosshook_view_model::install::{RunExecutableForm, RunStartError, RunValidationOutcome};
use crosshook_view_model::launch::LaunchPreview;
use crosshook_view_model::profile::editor::ProtonInstallOption;
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use futures_util::stream::{self, StreamExt as _};

use super::{RunExecutablePort, RunFeed, RunUpdate, StartedRun};
use crate::bridge::session::run_on;
use crate::bridge::{LocalFuture, LogUpdate, Session};

/// Classic's owner-conflict marker (`ActiveJobs`). Other Conflicts, notably a
/// busy prefix, remain ordinary runtime errors rather than this window's busy
/// state.
pub(super) const OWNER_BUSY: &str = "another run is already active for this window";
static NEXT_OWNER: AtomicU64 = AtomicU64::new(1);

/// The Install & Run port over the bootstrapped app: the Run EXE/MSI, Install
/// and Update services ([`RunExecutablePort`], [`super::InstallPort`],
/// [`super::UpdatePort`]) all run under its one owner.
#[derive(Clone)]
pub struct AppInstall {
    pub(super) app: BootstrappedApp,
    pub(super) owner: JobOwner,
}

impl AppInstall {
    /// A port with one stable owner per native window. Owner labels are local
    /// runtime ids, not user arguments or webview labels.
    pub fn new(session: &Session) -> Self {
        let serial = NEXT_OWNER.fetch_add(1, Ordering::Relaxed);
        Self {
            app: session.app().clone(),
            owner: JobOwner::new(format!("native-ui:install-route:{serial}")),
        }
    }
}

/// Detected Proton installs under the backend's default Steam root, as the
/// selects show them (shared by the three flows).
pub(super) fn list_proton_installs(
    app: BootstrappedApp,
) -> LocalFuture<Result<Vec<ProtonInstallOption>, ServiceError>> {
    let handle = app.clone();
    let work = run_on(&handle, async move {
        let installs = app.services().steam.list_proton_installs(None).await?;
        Ok::<_, AppError>(installs.iter().map(Into::into).collect())
    });
    Box::pin(async move { Ok(work.await??) })
}

fn start_failure(error: ServiceError) -> RunStartError {
    match error.kind {
        ServiceErrorKind::Conflict if error.message == OWNER_BUSY => RunStartError::Busy,
        ServiceErrorKind::Cancelled => RunStartError::Cancelled,
        _ => RunStartError::Runtime(error),
    }
}

fn validation_failure(error: ServiceStartError) -> RunValidationOutcome {
    match error {
        ServiceStartError::Validation(variant) => RunValidationOutcome::Invalid(variant.into()),
        ServiceStartError::Failed(error) => RunValidationOutcome::Failed(error.into()),
    }
}

fn start_error(error: ServiceStartError) -> RunStartError {
    match error {
        ServiceStartError::Validation(variant) => RunStartError::Validation(variant.into()),
        ServiceStartError::Failed(error) => start_failure(error.into()),
    }
}

/// Classic `buildRunExecutablePreviewRequest`, including its disabled network
/// isolation and game-only phase. The other request sections keep core's
/// defaults, which match Classic's empty/default configurations.
fn preview_request(form: RunExecutableForm, umu_preference: UmuPreference) -> LaunchRequest {
    LaunchRequest {
        method: "proton_run".to_owned(),
        game_path: form.executable_path.trim().to_owned(),
        runtime: RuntimeLaunchConfig {
            prefix_path: form.prefix_path.trim().to_owned(),
            proton_path: form.proton_path.trim().to_owned(),
            working_directory: form.working_directory.trim().to_owned(),
            ..RuntimeLaunchConfig::default()
        },
        steam: crosshook_core::launch::SteamLaunchConfig {
            steam_client_install_path: form.steam_client_install_path.trim().to_owned(),
            ..crosshook_core::launch::SteamLaunchConfig::default()
        },
        launch_game_only: true,
        network_isolation: false,
        umu_preference,
        ..LaunchRequest::default()
    }
}

impl RunExecutablePort for AppInstall {
    fn list_proton_installs(&self) -> LocalFuture<Result<Vec<ProtonInstallOption>, ServiceError>> {
        list_proton_installs(self.app.clone())
    }

    fn preview(
        &self,
        request: RunExecutableForm,
    ) -> LocalFuture<Result<LaunchPreview, ServiceError>> {
        let app = self.app.clone();
        let work = run_on(&self.app, async move {
            let preference = app.services().settings.load().await?.data.umu_preference;
            let request = preview_request(request, preference);
            let preview = tokio::task::spawn_blocking(move || build_launch_preview(&request))
                .await
                .map_err(AppError::from)?
                .map_err(|_| {
                    AppError::validation(
                        "game_path",
                        "The launch preview could not be built from these inputs.",
                    )
                })?;
            Ok::<_, AppError>(LaunchPreview::from(&preview))
        });
        Box::pin(async move { Ok(work.await??) })
    }

    fn validate(&self, request: RunExecutableForm) -> LocalFuture<RunValidationOutcome> {
        let app = self.app.clone();
        let work = run_on(&self.app, async move {
            app.services().run_executable.validate(request.into()).await
        });
        Box::pin(async move {
            match work.await {
                Ok(Ok(())) => RunValidationOutcome::Passed,
                Ok(Err(error)) => validation_failure(error),
                Err(error) => RunValidationOutcome::Failed(error),
            }
        })
    }

    fn start(&self, request: RunExecutableForm) -> LocalFuture<Result<StartedRun, RunStartError>> {
        let app = self.app.clone();
        let owner = self.owner.clone();
        let work = run_on(&self.app, async move {
            app.services()
                .run_executable
                .start(owner, request.into())
                .await
        });
        Box::pin(async move {
            let (response, run) = match work.await {
                Ok(Ok(started)) => started,
                Ok(Err(error)) => return Err(start_error(error)),
                Err(error) => return Err(RunStartError::Runtime(error)),
            };
            let run_id = run.run_id().to_owned();
            let updates = stream::unfold(Some(run), move |run| {
                let run_id = run_id.clone();
                async move {
                    let mut run = run?;
                    match run.next().await? {
                        RunEvent::Log(batch) => Some((
                            RunUpdate::Log {
                                run_id: run_id.clone(),
                                update: LogUpdate::from(batch),
                            },
                            Some(run),
                        )),
                        RunEvent::Finished(completion) => Some((
                            RunUpdate::Finished {
                                run_id: run_id.clone(),
                                completion: completion.map(Into::into),
                            },
                            None,
                        )),
                    }
                }
            });
            Ok(StartedRun {
                result: response.into(),
                feed: RunFeed::new(updates.boxed_local()),
            })
        })
    }

    fn cancel(&self) -> LocalFuture<()> {
        let app = self.app.clone();
        let owner = self.owner.clone();
        let work = run_on(&self.app, async move {
            app.services().run_executable.cancel(&owner)
        });
        Box::pin(async move {
            let _ = work.await;
        })
    }

    fn stop(&self) -> LocalFuture<()> {
        let app = self.app.clone();
        let owner = self.owner.clone();
        let work = run_on(&self.app, async move {
            app.services().run_executable.stop(&owner)
        });
        Box::pin(async move {
            let _ = work.await;
        })
    }
}

#[cfg(test)]
mod tests {
    use crosshook_view_model::install::{RunStage, RunValidationError};

    use super::*;

    #[test]
    fn the_preview_request_matches_classic() {
        let request = preview_request(
            RunExecutableForm {
                executable_path: " /games/setup.exe ".to_owned(),
                proton_path: " /proton/proton ".to_owned(),
                prefix_path: " /pfx ".to_owned(),
                working_directory: " /games ".to_owned(),
                steam_client_install_path: " /steam ".to_owned(),
            },
            UmuPreference::Proton,
        );
        assert_eq!(request.method, "proton_run");
        assert_eq!(request.game_path, "/games/setup.exe");
        assert_eq!(request.runtime.prefix_path, "/pfx");
        assert_eq!(request.runtime.proton_path, "/proton/proton");
        assert_eq!(request.runtime.working_directory, "/games");
        assert_eq!(request.steam.steam_client_install_path, "/steam");
        assert!(request.launch_game_only);
        assert!(!request.launch_trainer_only);
        assert!(!request.network_isolation);
        assert_eq!(request.umu_preference, UmuPreference::Proton);
    }

    #[test]
    fn start_errors_keep_validation_busy_cancellation_and_runtime_distinct() {
        assert_eq!(
            start_failure(ServiceError::new(ServiceErrorKind::Conflict, OWNER_BUSY)),
            RunStartError::Busy
        );
        assert_eq!(
            start_failure(ServiceError::new(ServiceErrorKind::Cancelled, "cancelled")),
            RunStartError::Cancelled
        );
        let prefix = start_failure(ServiceError::new(
            ServiceErrorKind::Conflict,
            "another operation is already running for this prefix",
        ));
        assert!(matches!(prefix, RunStartError::Runtime(_)));
        let validation = start_error(ServiceStartError::Validation(
            crosshook_core::run_executable::RunExecutableValidationError::ProtonPathMissing,
        ));
        assert_eq!(
            validation,
            RunStartError::Validation(RunValidationError::ProtonPathMissing)
        );
        assert_eq!(RunStage::default(), RunStage::Idle);
    }
}
