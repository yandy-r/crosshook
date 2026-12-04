//! Deterministic launch options for the Hero Detail pixel snapshots (M3-08):
//! every load answers at once with fixed records, and no write is expected.
//! The Offline sub-tab (the first one shown) draws a fixed readiness report.

use std::future::ready;
use std::rc::Rc;

use crosshook_ui::bridge::{
    command_args_test_load, environment_test_load, gamescope_test_load, mangohud_test_load,
    optimizations_test_load, CommandArgsLoad, CommandArgsSaveJob, CommandArgsSaveOutcome,
    EnvironmentLoad, EnvironmentSaveJob, EnvironmentSaveOutcome, GamescopeLoad, GamescopeSaveJob,
    GamescopeSaveOutcome, LaunchOptionsPort, LocalFuture, MangoHudLoad, MangoHudSaveJob,
    MangoHudSaveOutcome, OptimizationPresetAction, OptimizationsLoad, OptimizationsSaveJob,
    OptimizationsSaveOutcome, SteamPreviewRequest,
};
use crosshook_ui::platform::clipboard::MemoryClipboard;
use crosshook_ui::screens::launch::subtabs::LaunchOptionsHost;
use crosshook_view_model::launch::options::{
    BundledPreset, CapabilityStatus, CommandArgEntry, CommandArgs, EnvVarRecord, GamescopeRecord,
    MangoHudPreset, MangoHudRecord, OfflineReport, OptimizationEntry, OptimizationsRecord,
    SteamPreview, VerifiedTrainerHash,
};
use crosshook_view_model::{ServiceError, ServiceErrorKind};

/// The launch options host over [`FixedLaunchOptions`], without ProtonDB,
/// links or a nag board.
pub(super) fn host() -> LaunchOptionsHost {
    LaunchOptionsHost {
        port: Rc::new(FixedLaunchOptions),
        clipboard: Rc::new(MemoryClipboard::default()),
        announcer: None,
        overlays: None,
        protondb: None,
        links: None,
        nags: None,
        on_select: None,
    }
}

struct FixedLaunchOptions;

fn now<T: 'static>(value: T) -> LocalFuture<T> {
    Box::pin(ready(value))
}

fn refused<T: 'static>() -> LocalFuture<Result<T, ServiceError>> {
    now(Err(ServiceError::new(
        ServiceErrorKind::Unavailable,
        "not available in the snapshot fixture",
    )))
}

impl LaunchOptionsPort for FixedLaunchOptions {
    fn offline_readiness(&self, name: String) -> LocalFuture<Result<OfflineReport, ServiceError>> {
        now(Ok(OfflineReport {
            profile_name: name,
            score: 100,
            readiness_state: "ready".into(),
            trainer_type: "unknown".into(),
            checks: Vec::new(),
            blocking_reasons: Vec::new(),
            checked_at: "2026-12-01T08:30:00Z".into(),
            uncached: false,
        }))
    }

    fn verify_trainer_hash(
        &self,
        _: String,
    ) -> LocalFuture<Result<VerifiedTrainerHash, ServiceError>> {
        now(Ok(VerifiedTrainerHash {
            hash: "0".repeat(64),
            from_cache: true,
            file_size: 4096,
            uncached: false,
        }))
    }

    fn load_environment(&self, _: String) -> LocalFuture<Result<EnvironmentLoad, ServiceError>> {
        now(Ok(environment_test_load(&EnvVarRecord::default())))
    }

    fn save_environment(&self, _: EnvironmentSaveJob) -> LocalFuture<EnvironmentSaveOutcome> {
        now(EnvironmentSaveOutcome::Failed(ServiceError::new(
            ServiceErrorKind::Unavailable,
            "read-only fixture",
        )))
    }

    fn command_argument_catalog(&self) -> LocalFuture<Result<Vec<CommandArgEntry>, ServiceError>> {
        now(Ok(Vec::new()))
    }

    fn load_command_arguments(
        &self,
        _: String,
    ) -> LocalFuture<Result<CommandArgsLoad, ServiceError>> {
        now(Ok(command_args_test_load(&CommandArgs::default())))
    }

    fn save_command_arguments(&self, _: CommandArgsSaveJob) -> LocalFuture<CommandArgsSaveOutcome> {
        now(CommandArgsSaveOutcome::Failed(ServiceError::new(
            ServiceErrorKind::Unavailable,
            "read-only fixture",
        )))
    }

    fn optimization_catalog(&self) -> LocalFuture<Result<Vec<OptimizationEntry>, ServiceError>> {
        now(Ok(Vec::new()))
    }

    fn bundled_optimization_presets(
        &self,
    ) -> LocalFuture<Result<Vec<BundledPreset>, ServiceError>> {
        now(Ok(Vec::new()))
    }

    fn capabilities(&self) -> LocalFuture<Result<Vec<CapabilityStatus>, ServiceError>> {
        now(Ok(Vec::new()))
    }

    fn load_optimizations(
        &self,
        _: String,
    ) -> LocalFuture<Result<OptimizationsLoad, ServiceError>> {
        now(Ok(optimizations_test_load(&OptimizationsRecord::default())))
    }

    fn save_optimizations(&self, _: OptimizationsSaveJob) -> LocalFuture<OptimizationsSaveOutcome> {
        now(OptimizationsSaveOutcome::Failed(ServiceError::new(
            ServiceErrorKind::Unavailable,
            "read-only fixture",
        )))
    }

    fn optimization_preset(
        &self,
        _: OptimizationPresetAction,
    ) -> LocalFuture<Result<OptimizationsLoad, ServiceError>> {
        refused()
    }

    fn mangohud_presets(&self) -> LocalFuture<Result<Vec<MangoHudPreset>, ServiceError>> {
        now(Ok(Vec::new()))
    }

    fn load_mangohud(&self, _: String) -> LocalFuture<Result<MangoHudLoad, ServiceError>> {
        now(Ok(mangohud_test_load(&MangoHudRecord::default())))
    }

    fn save_mangohud(&self, _: MangoHudSaveJob) -> LocalFuture<MangoHudSaveOutcome> {
        now(MangoHudSaveOutcome::Failed(ServiceError::new(
            ServiceErrorKind::Unavailable,
            "read-only fixture",
        )))
    }

    fn load_gamescope(&self, _: String) -> LocalFuture<Result<GamescopeLoad, ServiceError>> {
        now(Ok(gamescope_test_load(&GamescopeRecord::default())))
    }

    fn save_gamescope(&self, _: GamescopeSaveJob) -> LocalFuture<GamescopeSaveOutcome> {
        now(GamescopeSaveOutcome::Failed(ServiceError::new(
            ServiceErrorKind::Unavailable,
            "read-only fixture",
        )))
    }

    fn steam_preview(
        &self,
        _: SteamPreviewRequest,
    ) -> LocalFuture<Result<SteamPreview, ServiceError>> {
        refused()
    }
}
