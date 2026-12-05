//! The Install flow's production port ([`super::InstallPort`] for
//! [`AppInstall`]) over `InstallService::{default_prefix_path, validate,
//! start_owned, cancel}`.
//!
//! `start_owned` returns the `ProcessRun` before the installer can exit; its
//! events are the installer's output, then one completion: the reviewable
//! `InstallGameResult` after a successful installer, or the error that ended
//! it. The result maps to the view-model's `InstallResult`, and the generated
//! `GameProfile` stays in the bridge as an opaque [`GeneratedProfile`] for the
//! review.

use crosshook_app::services::RunEvent;
use crosshook_core::install::InstallGameResult;
use crosshook_view_model::install::{
    install_start_failure, install_validation_outcome, InstallGameForm, InstallResult,
    InstallStartError, InstallValidationOutcome,
};
use crosshook_view_model::launch::options::BundledPreset;
use crosshook_view_model::profile::editor::ProtonInstallOption;
use crosshook_view_model::ServiceError;
use futures_util::stream::StreamExt as _;

use super::app::{list_proton_installs, AppInstall};
use super::{
    GeneratedProfile, InstallPort, InstalledGame, InstallerFeed, InstallerUpdate, LocalFuture,
    StartedInstaller,
};
use crate::bridge::session::run_on;

impl InstallPort for AppInstall {
    fn bundled_presets(&self) -> LocalFuture<Result<Vec<BundledPreset>, ServiceError>> {
        let app = self.app.clone();
        let work = run_on(&self.app, async move {
            crate::bridge::launch_options::bundled_presets(&app).await
        });
        Box::pin(async move { work.await? })
    }

    fn list_proton_installs(&self) -> LocalFuture<Result<Vec<ProtonInstallOption>, ServiceError>> {
        list_proton_installs(self.app.clone())
    }

    fn resolve_default_prefix(
        &self,
        profile_name: String,
    ) -> LocalFuture<Result<String, ServiceError>> {
        let app = self.app.clone();
        let work = run_on(&self.app, async move {
            app.services()
                .install
                .default_prefix_path(profile_name)
                .await
        });
        Box::pin(async move { Ok(work.await??) })
    }

    fn validate(&self, request: InstallGameForm) -> LocalFuture<InstallValidationOutcome> {
        let app = self.app.clone();
        let work = run_on(&self.app, async move {
            app.services().install.validate(request.into()).await
        });
        Box::pin(async move {
            match work.await {
                Ok(result) => install_validation_outcome(result),
                Err(error) => InstallValidationOutcome::Failed(error),
            }
        })
    }

    fn start(
        &self,
        request: InstallGameForm,
    ) -> LocalFuture<Result<StartedInstaller, InstallStartError>> {
        let app = self.app.clone();
        let owner = self.owner.clone();
        let work = run_on(&self.app, async move {
            app.services()
                .install
                .start_owned(owner, request.into())
                .await
        });
        Box::pin(async move {
            let run = match work.await {
                Ok(Ok(run)) => run,
                Ok(Err(error)) => return Err(install_start_failure(error.into())),
                Err(error) => return Err(InstallStartError::Runtime(error)),
            };
            let run_id = run.run_id().to_owned();
            let feed_run_id = run_id.clone();
            let feed = InstallerFeed::new(
                futures_util::stream::unfold(Some(run), move |run| {
                    let run_id = feed_run_id.clone();
                    async move {
                        let mut run = run?;
                        match run.next().await? {
                            RunEvent::Log(batch) => Some((
                                InstallerUpdate::Log {
                                    run_id,
                                    update: batch.into(),
                                },
                                Some(run),
                            )),
                            RunEvent::Finished(completion) => Some((
                                InstallerUpdate::Finished {
                                    run_id,
                                    completion: completion.map(|done| {
                                        done.map(|game| Box::new(installed(game)))
                                            .map_err(ServiceError::from)
                                    }),
                                },
                                None,
                            )),
                        }
                    }
                })
                .boxed_local(),
            );
            Ok(StartedInstaller { run_id, feed })
        })
    }

    fn cancel(&self) -> LocalFuture<()> {
        let app = self.app.clone();
        let owner = self.owner.clone();
        let work = run_on(
            &self.app,
            async move { app.services().install.cancel(&owner) },
        );
        Box::pin(async move {
            let _ = work.await;
        })
    }
}

/// The service's result as the review sees it, with the generated profile
/// kept beside it.
fn installed(game: InstallGameResult) -> InstalledGame {
    InstalledGame {
        result: InstallResult::from(game.clone()),
        profile: GeneratedProfile(game.profile),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_result_maps_and_the_generated_profile_is_kept_beside_it() {
        let mut profile = crosshook_core::profile::GameProfile::default();
        profile.game.executable_path = "/pfx/drive_c/Game/Game.exe".to_owned();
        profile.runtime.working_directory = "/pfx/drive_c/Game".to_owned();
        let installed = installed(InstallGameResult {
            succeeded: true,
            message: "Installer completed. Review the generated profile.".to_owned(),
            helper_log_path: "/logs/install.log".to_owned(),
            profile_name: "game".to_owned(),
            needs_executable_confirmation: true,
            discovered_game_executable_candidates: vec!["/pfx/drive_c/Game/Game.exe".to_owned()],
            profile,
        });
        assert_eq!(
            installed.result.executable_path,
            "/pfx/drive_c/Game/Game.exe"
        );
        assert_eq!(installed.result.working_directory, "/pfx/drive_c/Game");
        assert_eq!(installed.result.helper_log_path, "/logs/install.log");
        assert_eq!(
            installed.profile.0.game.executable_path,
            "/pfx/drive_c/Game/Game.exe"
        );
    }
}
