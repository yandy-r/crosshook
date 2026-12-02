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
//!   offline service's own checks, run on the app runtime; both answer
//!   `Unavailable` when the metadata store is disabled.
//! - **Environment.** The record is the profile's whole
//!   `launch.custom_env_vars`. Every write goes through `ProfileWriter::save_with_origin`
//!   (tagged with its save request id) with the autosave revision check, the flow shared with the Trainer tab
//!   ([`super::hero_trainer`]): a file changed since the tab loaded it is
//!   refused instead of overwritten, and "Keep my changes" writes the record
//!   onto the newer file. Like Classic's environment autosave this is a full
//!   profile save, which invalidates the cached health snapshot.
//! - **Revisions** are hashed as [`super::profile_autosave`] hashes them, so
//!   the autosave machine recognises its own `profiles-changed` echo.

mod app;
mod command_args;
mod environment;
mod protondb;
mod restore;
mod steam;

use crosshook_view_model::launch::options::{
    CommandArgEntry, OfflineReport, SteamPreview, VerifiedTrainerHash,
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
pub use protondb::{enabled_option_ids, AppProtonDb, ProtonDbPort};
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
    /// The Steam launch options line and its advisories for `request`.
    fn steam_preview(
        &self,
        request: SteamPreviewRequest,
    ) -> LocalFuture<Result<SteamPreview, ServiceError>>;
}

#[cfg(all(test, feature = "test-support"))]
mod tests;
