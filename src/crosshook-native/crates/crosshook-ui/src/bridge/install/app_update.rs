//! The Update flow's production port ([`super::UpdatePort`] for
//! [`AppInstall`]) over `UpdateService::{validate, start, cancel}` and the
//! profile store.
//!
//! Listing is Classic's `loadProfiles`: the saved names, each loaded and
//! kept when its launch method is `proton_run`; a profile that fails to load
//! is counted (`skipped`), never fatal. `start` returns the run before the
//! updater can exit; its events are the updater's output, then one completion
//! with the exit code or signal.

use crosshook_app::bootstrap::BootstrappedApp;
use crosshook_app::services::RunEvent;
use crosshook_app::AppError;
use crosshook_view_model::install::{
    update_start_failure, update_validation_outcome, UpdateCompletion, UpdateGameForm,
    UpdateProfileList, UpdateProfileSource, UpdateResult, UpdateStartError,
    UpdateValidationOutcome,
};
use crosshook_view_model::profile::editor::ProtonInstallOption;
use crosshook_view_model::ServiceError;
use futures_util::stream::StreamExt as _;

use super::app::{list_proton_installs, AppInstall};
use super::{LocalFuture, StartedUpdater, UpdatePort, UpdaterFeed, UpdaterUpdate};
use crate::bridge::session::run_on;

impl UpdatePort for AppInstall {
    fn list_proton_installs(&self) -> LocalFuture<Result<Vec<ProtonInstallOption>, ServiceError>> {
        list_proton_installs(self.app.clone())
    }

    fn list_profiles(&self) -> LocalFuture<Result<UpdateProfileList, ServiceError>> {
        let app = self.app.clone();
        let work = run_on(&self.app, async move { proton_run_profiles(app).await });
        Box::pin(async move { Ok(work.await??) })
    }

    fn load_profile(&self, name: String) -> LocalFuture<Result<UpdateProfileSource, ServiceError>> {
        let app = self.app.clone();
        let work = run_on(&self.app, async move {
            let profile = app.services().profiles.load(name).await?;
            Ok::<_, crosshook_app::AppError>(UpdateProfileSource {
                proton_path: profile.runtime.proton_path,
                prefix_path: profile.runtime.prefix_path,
                steam_app_id: profile.steam.app_id,
                custom_cover_art_path: profile.game.custom_cover_art_path,
            })
        });
        Box::pin(async move { Ok(work.await??) })
    }

    fn validate(&self, request: UpdateGameForm) -> LocalFuture<UpdateValidationOutcome> {
        let app = self.app.clone();
        let work = run_on(&self.app, async move {
            app.services().update.validate(request.into()).await
        });
        Box::pin(async move {
            match work.await {
                Ok(result) => update_validation_outcome(result),
                Err(error) => UpdateValidationOutcome::Failed(error),
            }
        })
    }

    fn start(
        &self,
        request: UpdateGameForm,
    ) -> LocalFuture<Result<StartedUpdater, UpdateStartError>> {
        let app = self.app.clone();
        let owner = self.owner.clone();
        let work = run_on(&self.app, async move {
            app.services().update.start(owner, request.into()).await
        });
        Box::pin(async move {
            let (response, run) = match work.await {
                Ok(Ok(started)) => started,
                Ok(Err(error)) => return Err(update_start_failure(error.into())),
                Err(error) => return Err(UpdateStartError::Runtime(error)),
            };
            let result = UpdateResult::from(response);
            let run_id = result.run_id.clone();
            let feed_run_id = run_id.clone();
            let feed = UpdaterFeed::new(
                futures_util::stream::unfold(Some(run), move |run| {
                    let run_id = feed_run_id.clone();
                    async move {
                        let mut run = run?;
                        match run.next().await? {
                            RunEvent::Log(batch) => Some((
                                UpdaterUpdate::Log {
                                    run_id,
                                    update: batch.into(),
                                },
                                Some(run),
                            )),
                            RunEvent::Finished(completion) => Some((
                                UpdaterUpdate::Finished {
                                    run_id,
                                    completion: completion.map(UpdateCompletion::from),
                                },
                                None,
                            )),
                        }
                    }
                })
                .boxed_local(),
            );
            Ok(StartedUpdater { result, feed })
        })
    }

    fn cancel(&self) -> LocalFuture<()> {
        let app = self.app.clone();
        let owner = self.owner.clone();
        let work = run_on(
            &self.app,
            async move { app.services().update.cancel(&owner) },
        );
        Box::pin(async move {
            let _ = work.await;
        })
    }
}

/// Classic `loadProfiles`: the saved names whose profile launches with
/// `proton_run`, and how many profiles could not be loaded.
async fn proton_run_profiles(app: BootstrappedApp) -> Result<UpdateProfileList, AppError> {
    let services = app.services();
    let names = services.profiles.list().await?;
    let mut proton_run_profiles = Vec::new();
    let mut skipped = 0;
    for name in names {
        match services.profiles.load(name.clone()).await {
            Ok(profile) if profile.launch.method.trim() == "proton_run" => {
                proton_run_profiles.push(name);
            }
            Ok(_) => {}
            Err(_) => skipped += 1,
        }
    }
    Ok(UpdateProfileList {
        proton_run_profiles,
        skipped,
    })
}
