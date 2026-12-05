//! Launch options sub-tabs: the service calls behind Hero Detail's Offline
//! and Environment tabs.
//!
//! [`LaunchOptionsPort`] answers both tabs' reads and the Environment tab's
//! autosave; [`AppLaunchOptions`] is the production port over
//! `crosshook-app`, and tests inject their own. Everything crosses the
//! boundary as plain view-model data: an offline readiness report, a
//! verified trainer hash, or a profile's custom environment variables as one
//! record.
//!
//! - **Offline.** `offline_readiness` and `verify_trainer_hash` are the
//!   offline service's own checks, run on the app runtime; without a usable
//!   metadata store both still answer, marked `uncached`.
//! - **Environment.** The record is the profile's whole
//!   `launch.custom_env_vars`. Every write goes through `ProfileWriter::save_with_origin`
//!   (tagged with its save request id) with the autosave revision check, the flow shared with the Trainer tab
//!   ([`super::hero_trainer`]): a file changed since the tab loaded it is
//!   refused instead of overwritten, and "Keep my changes" writes the record
//!   onto the newer file. Like Classic's environment autosave this is a full
//!   profile save, which invalidates the cached health snapshot.
//! - **Optimizations.** The record is `launch.optimizations` with the active
//!   preset and the saved presets; toggles are a section save
//!   (`save_launch_optimizations_with_origin`, no health invalidation) behind
//!   the same revision check ([`record`]), and the preset actions are the
//!   preset services, each followed by a re-read.
//! - **MangoHud.** The record is `launch.mangohud` without its unknown keys;
//!   edits are a section save (`save_mangohud_config_with_origin`) behind the
//!   same revision check, and the presets are the built-in catalog's.
//! - **Gamescope.** The record is `launch.gamescope` without its unknown
//!   keys; edits are a section save (`save_gamescope_config_with_origin`)
//!   behind the same revision check.
//! - **Revisions** are hashed as [`super::profile_autosave`] hashes them, so
//!   the autosave machine recognises its own `profiles-changed` echo.

mod app;
mod command_args;
mod environment;
mod gamescope;
mod mangohud;
mod optimizations;
pub(in crate::bridge) use optimizations::bundled_presets;
mod protondb;
mod record;
mod restore;
mod steam;

use crosshook_view_model::launch::options::{
    BundledPreset, CapabilityStatus, CommandArgEntry, MangoHudPreset, OfflineReport,
    OptimizationEntry, SteamPreview, VerifiedTrainerHash,
};
use crosshook_view_model::ServiceError;

use super::call::LocalFuture;

pub use app::AppLaunchOptions;
#[cfg(any(test, feature = "test-support"))]
pub use command_args::command_args_test_load;
pub use command_args::{
    apply_command_args, command_args_revision, CommandArgsLoad, CommandArgsSaveJob,
    CommandArgsSaveOutcome,
};
#[cfg(any(test, feature = "test-support"))]
pub use environment::environment_test_load;
pub use environment::{
    apply_env_vars, environment_revision, EnvironmentLoad, EnvironmentSaveJob,
    EnvironmentSaveOutcome,
};
#[cfg(any(test, feature = "test-support"))]
pub use gamescope::gamescope_test_load;
pub use gamescope::{gamescope_revision, GamescopeLoad, GamescopeSaveJob, GamescopeSaveOutcome};
#[cfg(any(test, feature = "test-support"))]
pub use mangohud::mangohud_test_load;
pub use mangohud::{mangohud_revision, MangoHudLoad, MangoHudSaveJob, MangoHudSaveOutcome};
pub(in crate::bridge) use optimizations::capabilities as host_capabilities;
#[cfg(any(test, feature = "test-support"))]
pub use optimizations::optimizations_test_load;
pub use optimizations::{
    optimizations_revision, OptimizationPresetAction, OptimizationsLoad, OptimizationsSaveJob,
    OptimizationsSaveOutcome,
};
pub use protondb::{enabled_option_ids, AppProtonDb, ProtonDbPort};
pub use record::{RecordLoad, RecordSaveJob, RecordSaveOutcome};
pub use restore::restore_missing_env;
pub use steam::SteamPreviewRequest;

/// The service calls the Offline and Environment sub-tabs need. Every future
/// resolves off the foreground thread's critical path.
pub trait LaunchOptionsPort: 'static {
    /// The offline readiness report of profile `name`: its checks, score and
    /// the reasons a trainer launch is blocked.
    fn offline_readiness(&self, name: String) -> LocalFuture<Result<OfflineReport, ServiceError>>;
    /// The SHA-256 and size of profile `name`'s trainer file, served from the
    /// metadata cache once the file is unchanged since the last check.
    fn verify_trainer_hash(
        &self,
        name: String,
    ) -> LocalFuture<Result<VerifiedTrainerHash, ServiceError>>;
    /// The custom environment variables of profile `name`, as the tab loads them.
    fn load_environment(&self, name: String) -> LocalFuture<Result<EnvironmentLoad, ServiceError>>;
    /// Writes `job` through `ProfileWriter::save_with_origin`.
    fn save_environment(&self, job: EnvironmentSaveJob) -> LocalFuture<EnvironmentSaveOutcome>;
    /// The curated command-argument catalog, in catalog order.
    fn command_argument_catalog(&self) -> LocalFuture<Result<Vec<CommandArgEntry>, ServiceError>>;
    /// The command arguments of profile `name`, as the tab loads them.
    fn load_command_arguments(
        &self,
        name: String,
    ) -> LocalFuture<Result<CommandArgsLoad, ServiceError>>;
    /// Writes `job` through `ProfileWriter::save_command_arguments_with_origin`.
    fn save_command_arguments(
        &self,
        job: CommandArgsSaveJob,
    ) -> LocalFuture<CommandArgsSaveOutcome>;
    /// The launch optimization catalog, in catalog order.
    fn optimization_catalog(&self) -> LocalFuture<Result<Vec<OptimizationEntry>, ServiceError>>;
    /// The bundled optimization presets of the metadata catalog.
    fn bundled_optimization_presets(&self)
        -> LocalFuture<Result<Vec<BundledPreset>, ServiceError>>;
    /// The host capabilities, from the cached readiness snapshot.
    fn capabilities(&self) -> LocalFuture<Result<Vec<CapabilityStatus>, ServiceError>>;
    /// The launch optimizations of profile `name`, as the tab loads them.
    fn load_optimizations(
        &self,
        name: String,
    ) -> LocalFuture<Result<OptimizationsLoad, ServiceError>>;
    /// Writes `job` through `ProfileWriter::save_launch_optimizations_with_origin`.
    fn save_optimizations(
        &self,
        job: OptimizationsSaveJob,
    ) -> LocalFuture<OptimizationsSaveOutcome>;
    /// Runs a preset action and re-reads the profile's optimizations.
    fn optimization_preset(
        &self,
        action: OptimizationPresetAction,
    ) -> LocalFuture<Result<OptimizationsLoad, ServiceError>>;
    /// The built-in MangoHud display presets, in catalog order.
    fn mangohud_presets(&self) -> LocalFuture<Result<Vec<MangoHudPreset>, ServiceError>>;
    /// The MangoHud section of profile `name`, as the tab loads it.
    fn load_mangohud(&self, name: String) -> LocalFuture<Result<MangoHudLoad, ServiceError>>;
    /// Writes `job` through `ProfileWriter::save_mangohud_config_with_origin`.
    fn save_mangohud(&self, job: MangoHudSaveJob) -> LocalFuture<MangoHudSaveOutcome>;
    /// The gamescope section of profile `name`, as the tab loads it.
    fn load_gamescope(&self, name: String) -> LocalFuture<Result<GamescopeLoad, ServiceError>>;
    /// Writes `job` through `ProfileWriter::save_gamescope_config_with_origin`.
    fn save_gamescope(&self, job: GamescopeSaveJob) -> LocalFuture<GamescopeSaveOutcome>;
    /// The Steam launch options line and its advisories for `request`.
    fn steam_preview(
        &self,
        request: SteamPreviewRequest,
    ) -> LocalFuture<Result<SteamPreview, ServiceError>>;
}

#[cfg(all(test, feature = "test-support"))]
mod tests;
