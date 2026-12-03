//! [`AppLaunchOptions`]: the production [`LaunchOptionsPort`] over `crosshook-app`.
//!
//! Reads and writes run on the app runtime through [`run_on`], like every
//! other port; errors reach the view as sanitized `ServiceError`s.

use crosshook_app::bootstrap::BootstrappedApp;
use crosshook_view_model::launch::options::{
    BundledPreset, CapabilityStatus, CommandArgEntry, MangoHudPreset, OfflineReport,
    OptimizationEntry, SteamPreview, VerifiedTrainerHash,
};
use crosshook_view_model::ServiceError;

use super::super::call::LocalFuture;
use super::super::session::run_on;
use super::super::Session;
use super::environment::{self, EnvironmentLoad};
use super::{command_args, gamescope, mangohud, optimizations, steam};
use super::{
    CommandArgsLoad, CommandArgsSaveJob, CommandArgsSaveOutcome, EnvironmentSaveJob,
    EnvironmentSaveOutcome, GamescopeLoad, GamescopeSaveJob, GamescopeSaveOutcome,
    LaunchOptionsPort, MangoHudLoad, MangoHudSaveJob, MangoHudSaveOutcome,
    OptimizationPresetAction, OptimizationsLoad, OptimizationsSaveJob, OptimizationsSaveOutcome,
    SteamPreviewRequest,
};

/// The launch options port over the bootstrapped app.
#[derive(Clone)]
pub struct AppLaunchOptions {
    app: BootstrappedApp,
}

impl AppLaunchOptions {
    /// A port over the session's app.
    pub fn new(session: &Session) -> Self {
        Self {
            app: session.app().clone(),
        }
    }

    /// A port over a test fixture's app.
    #[cfg(feature = "test-support")]
    pub fn for_fixture(fixture: &super::super::fixture::FixtureApp) -> Self {
        Self {
            app: fixture.app().clone(),
        }
    }
}

impl LaunchOptionsPort for AppLaunchOptions {
    fn offline_readiness(&self, name: String) -> LocalFuture<Result<OfflineReport, ServiceError>> {
        let app = self.app.clone();
        let work = run_on(&self.app, async move {
            app.services().offline.check_readiness(name).await
        });
        Box::pin(async move { Ok(work.await??.into()) })
    }

    fn verify_trainer_hash(
        &self,
        name: String,
    ) -> LocalFuture<Result<VerifiedTrainerHash, ServiceError>> {
        let app = self.app.clone();
        let work = run_on(&self.app, async move {
            app.services().offline.verify_trainer_hash(name).await
        });
        Box::pin(async move { Ok(work.await??.into()) })
    }

    fn load_environment(&self, name: String) -> LocalFuture<Result<EnvironmentLoad, ServiceError>> {
        let app = self.app.clone();
        let work = run_on(
            &self.app,
            async move { environment::load(&app, name).await },
        );
        Box::pin(async move { work.await? })
    }

    fn save_environment(&self, job: EnvironmentSaveJob) -> LocalFuture<EnvironmentSaveOutcome> {
        let work = run_on(&self.app, environment::write(self.app.clone(), job));
        Box::pin(async move {
            work.await
                .unwrap_or_else(|error: ServiceError| EnvironmentSaveOutcome::Failed(error))
        })
    }

    fn command_argument_catalog(&self) -> LocalFuture<Result<Vec<CommandArgEntry>, ServiceError>> {
        let app = self.app.clone();
        let work = run_on(&self.app, async move { command_args::catalog(&app).await });
        Box::pin(work)
    }

    fn load_command_arguments(
        &self,
        name: String,
    ) -> LocalFuture<Result<CommandArgsLoad, ServiceError>> {
        let app = self.app.clone();
        let work = run_on(
            &self.app,
            async move { command_args::load(&app, name).await },
        );
        Box::pin(async move { work.await? })
    }

    fn save_command_arguments(
        &self,
        job: CommandArgsSaveJob,
    ) -> LocalFuture<CommandArgsSaveOutcome> {
        let work = run_on(&self.app, command_args::write(self.app.clone(), job));
        Box::pin(async move { work.await.unwrap_or_else(CommandArgsSaveOutcome::Failed) })
    }

    fn optimization_catalog(&self) -> LocalFuture<Result<Vec<OptimizationEntry>, ServiceError>> {
        let app = self.app.clone();
        let work = run_on(&self.app, async move { optimizations::catalog(&app).await });
        Box::pin(work)
    }

    fn bundled_optimization_presets(
        &self,
    ) -> LocalFuture<Result<Vec<BundledPreset>, ServiceError>> {
        let app = self.app.clone();
        let work = run_on(&self.app, async move {
            optimizations::bundled_presets(&app).await
        });
        Box::pin(async move { work.await? })
    }

    fn capabilities(&self) -> LocalFuture<Result<Vec<CapabilityStatus>, ServiceError>> {
        let app = self.app.clone();
        let work = run_on(
            &self.app,
            async move { optimizations::capabilities(&app).await },
        );
        Box::pin(async move { work.await? })
    }

    fn load_optimizations(
        &self,
        name: String,
    ) -> LocalFuture<Result<OptimizationsLoad, ServiceError>> {
        let app = self.app.clone();
        let work = run_on(
            &self.app,
            async move { optimizations::load(&app, name).await },
        );
        Box::pin(async move { work.await? })
    }

    fn save_optimizations(
        &self,
        job: OptimizationsSaveJob,
    ) -> LocalFuture<OptimizationsSaveOutcome> {
        let work = run_on(&self.app, optimizations::write(self.app.clone(), job));
        Box::pin(async move { work.await.unwrap_or_else(OptimizationsSaveOutcome::Failed) })
    }

    fn optimization_preset(
        &self,
        action: OptimizationPresetAction,
    ) -> LocalFuture<Result<OptimizationsLoad, ServiceError>> {
        let app = self.app.clone();
        let work = run_on(&self.app, async move {
            optimizations::preset(&app, action).await
        });
        Box::pin(async move { work.await? })
    }

    fn mangohud_presets(&self) -> LocalFuture<Result<Vec<MangoHudPreset>, ServiceError>> {
        let app = self.app.clone();
        let work = run_on(&self.app, async move { mangohud::presets(&app).await });
        Box::pin(work)
    }

    fn load_mangohud(&self, name: String) -> LocalFuture<Result<MangoHudLoad, ServiceError>> {
        let app = self.app.clone();
        let work = run_on(&self.app, async move { mangohud::load(&app, name).await });
        Box::pin(async move { work.await? })
    }

    fn save_mangohud(&self, job: MangoHudSaveJob) -> LocalFuture<MangoHudSaveOutcome> {
        let work = run_on(&self.app, mangohud::write(self.app.clone(), job));
        Box::pin(async move { work.await.unwrap_or_else(MangoHudSaveOutcome::Failed) })
    }

    fn load_gamescope(&self, name: String) -> LocalFuture<Result<GamescopeLoad, ServiceError>> {
        let app = self.app.clone();
        let work = run_on(&self.app, async move { gamescope::load(&app, name).await });
        Box::pin(async move { work.await? })
    }

    fn save_gamescope(&self, job: GamescopeSaveJob) -> LocalFuture<GamescopeSaveOutcome> {
        let work = run_on(&self.app, gamescope::write(self.app.clone(), job));
        Box::pin(async move { work.await.unwrap_or_else(GamescopeSaveOutcome::Failed) })
    }

    fn steam_preview(
        &self,
        request: SteamPreviewRequest,
    ) -> LocalFuture<Result<SteamPreview, ServiceError>> {
        let app = self.app.clone();
        let work = run_on(
            &self.app,
            async move { steam::preview(&app, request).await },
        );
        Box::pin(async move { work.await? })
    }
}
