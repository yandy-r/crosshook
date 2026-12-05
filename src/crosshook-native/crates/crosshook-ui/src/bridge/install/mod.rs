//! Install & Run service ports: the ad-hoc Run EXE/MSI flow, the Install flow
//! and the Update flow, all over the one window owner ([`AppInstall`]).
//!
//! Every feed is handle-first: it wraps the `ProcessRun` the service returns,
//! already subscribed before the child can exit. Its terminal event carries
//! the typed completion after the service's final log drain, and every event
//! carries its `run_id`, so a stale feed cannot write into a newer run's log.
//! Views keep one feed per `run_id` in a [`Keyed`](super::Keyed); nothing
//! polls.

use crosshook_view_model::install::{
    InstallGameForm, InstallResult, InstallStartError, InstallValidationOutcome, RunCompletion,
    RunExecutableForm, RunResult, RunStartError, RunValidationOutcome, UpdateCompletion,
    UpdateGameForm, UpdateProfileList, UpdateProfileSource, UpdateResult, UpdateStartError,
    UpdateValidationOutcome,
};
use crosshook_view_model::launch::options::BundledPreset;
use crosshook_view_model::launch::LaunchPreview;
use crosshook_view_model::profile::editor::ProtonInstallOption;
use crosshook_view_model::ServiceError;
use futures_util::stream::LocalBoxStream;

use super::call::{EventSource, LocalFuture};
use super::streams::LogUpdate;

mod app;
mod app_install;
mod app_update;
mod host;
#[cfg(all(test, feature = "test-support"))]
mod integration;
mod lutris;
mod review;
mod review_editor;

pub use app::AppInstall;
pub use host::install_host;
pub use lutris::{
    AppLutris, LutrisImportFeed, LutrisImportPort, LutrisImportUpdate, PreparedLutris,
    StartedLutrisImport,
};
pub use review::{
    apply_review_draft, review_base, AppInstallReview, GeneratedProfile, InstallReviewPort,
    ReviewProfile,
};
#[cfg(feature = "test-support")]
pub(crate) use review_editor::seeded as seeded_review_editor;
pub use review_editor::{review_editor_factory, review_with_edits, ReviewEditorFactory};

/// One event of an ad-hoc executable run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunUpdate {
    /// Output, a dropped-output notice, or a final-drain truncation notice.
    Log {
        /// The run that produced it.
        run_id: String,
        /// The output update.
        update: LogUpdate,
    },
    /// The run ended after its final drain and throwaway-prefix cleanup.
    Finished {
        /// The run that ended.
        run_id: String,
        /// Its exit status, or `None` when supervision ended without one.
        completion: Option<RunCompletion>,
    },
}

/// A run's typed, handle-first event stream.
pub struct RunFeed(LocalBoxStream<'static, RunUpdate>);

impl RunFeed {
    /// Wraps a stream of run updates (the production `ProcessRun`, or a test
    /// channel). The id remains on every event so stale feeds cannot write
    /// into a newer run's log.
    pub fn new(stream: LocalBoxStream<'static, RunUpdate>) -> Self {
        Self(stream)
    }
}

impl EventSource for RunFeed {
    type Item = RunUpdate;

    async fn next(&mut self) -> Option<RunUpdate> {
        futures_util::stream::StreamExt::next(&mut self.0).await
    }
}

/// A successfully spawned run and its already-subscribed event stream.
pub struct StartedRun {
    /// The launch acknowledgement shown by the form.
    pub result: RunResult,
    /// The run's output and terminal status.
    pub feed: RunFeed,
}

/// The service calls the Run EXE/MSI screen needs.
pub trait RunExecutablePort: 'static {
    /// Detected Proton installs under the backend's default Steam root.
    fn list_proton_installs(&self) -> LocalFuture<Result<Vec<ProtonInstallOption>, ServiceError>>;
    /// Builds the form's launch preview with the global umu preference.
    fn preview(
        &self,
        request: RunExecutableForm,
    ) -> LocalFuture<Result<LaunchPreview, ServiceError>>;
    /// Validates without provisioning or spawning.
    fn validate(&self, request: RunExecutableForm) -> LocalFuture<RunValidationOutcome>;
    /// Starts one owner-scoped supervised run.
    fn start(&self, request: RunExecutableForm) -> LocalFuture<Result<StartedRun, RunStartError>>;
    /// Cancels only this native window's run (SIGTERM, then the bounded grace).
    fn cancel(&self) -> LocalFuture<()>;
    /// Stops only this native window's run (SIGKILL at once).
    fn stop(&self) -> LocalFuture<()>;
}

/// What a successful installer leaves the UI: the result as the model shows
/// it and the generated profile the review saves (opaque to views).
#[derive(Debug, Clone, PartialEq)]
pub struct InstalledGame {
    /// The review-facing result.
    pub result: InstallResult,
    /// The profile the installer generated; the review keeps it until the
    /// next install or a reset.
    pub profile: GeneratedProfile,
}

/// One event of an install run.
#[derive(Debug, Clone, PartialEq)]
pub enum InstallerUpdate {
    /// Installer output (or a dropped-output or truncation notice).
    Log {
        /// The run that produced it.
        run_id: String,
        /// The output update.
        update: LogUpdate,
    },
    /// The run ended after its final drain and prefix sweep: the reviewable
    /// result, the error that ended it, or `None` when the job ended before
    /// reporting.
    Finished {
        /// The run that ended.
        run_id: String,
        /// The result or the error that ended it.
        completion: Option<Result<Box<InstalledGame>, ServiceError>>,
    },
}

/// An install run's typed, handle-first event stream.
pub struct InstallerFeed(LocalBoxStream<'static, InstallerUpdate>);

impl InstallerFeed {
    /// Wraps a stream of install updates (the production `ProcessRun`, or a
    /// test channel).
    pub fn new(stream: LocalBoxStream<'static, InstallerUpdate>) -> Self {
        Self(stream)
    }
}

impl EventSource for InstallerFeed {
    type Item = InstallerUpdate;

    async fn next(&mut self) -> Option<InstallerUpdate> {
        futures_util::stream::StreamExt::next(&mut self.0).await
    }
}

/// A spawned installer and its already-subscribed event stream. Unlike Run,
/// the install's message and log path arrive only with the result.
pub struct StartedInstaller {
    /// The job id; every event of the run carries it.
    pub run_id: String,
    /// The run's output and terminal result.
    pub feed: InstallerFeed,
}

/// One event of an update run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdaterUpdate {
    /// Updater output (or a dropped-output or truncation notice).
    Log {
        /// The run that produced it.
        run_id: String,
        /// The output update.
        update: LogUpdate,
    },
    /// The run ended after its final drain and prefix sweep.
    Finished {
        /// The run that ended.
        run_id: String,
        /// Its exit code or signal, or `None` when supervision ended
        /// without one.
        completion: Option<UpdateCompletion>,
    },
}

/// An update run's typed, handle-first event stream.
pub struct UpdaterFeed(LocalBoxStream<'static, UpdaterUpdate>);

impl UpdaterFeed {
    /// Wraps a stream of update updates (the production `ProcessRun`, or a
    /// test channel).
    pub fn new(stream: LocalBoxStream<'static, UpdaterUpdate>) -> Self {
        Self(stream)
    }
}

impl EventSource for UpdaterFeed {
    type Item = UpdaterUpdate;

    async fn next(&mut self) -> Option<UpdaterUpdate> {
        futures_util::stream::StreamExt::next(&mut self.0).await
    }
}

/// A spawned updater and its already-subscribed event stream.
pub struct StartedUpdater {
    /// The launch acknowledgement: message, log path and run id.
    pub result: UpdateResult,
    /// The run's output and terminal status.
    pub feed: UpdaterFeed,
}

/// The service calls the Install screen needs.
pub trait InstallPort: 'static {
    /// Detected Proton installs under the backend's default Steam root.
    fn list_proton_installs(&self) -> LocalFuture<Result<Vec<ProtonInstallOption>, ServiceError>>;
    /// The suggested default prefix of a profile name (`<prefix
    /// root>/<slug>`).
    fn resolve_default_prefix(
        &self,
        profile_name: String,
    ) -> LocalFuture<Result<String, ServiceError>>;
    /// Validates without provisioning or spawning.
    fn validate(&self, request: InstallGameForm) -> LocalFuture<InstallValidationOutcome>;
    /// Starts one owner-scoped supervised installer run.
    fn start(
        &self,
        request: InstallGameForm,
    ) -> LocalFuture<Result<StartedInstaller, InstallStartError>>;
    /// Cancels only this native window's install (SIGTERM, then the bounded
    /// grace, then the prefix sweep).
    fn cancel(&self) -> LocalFuture<()>;
    /// The bundled launch optimization presets (the preset picker's
    /// built-in group).
    fn bundled_presets(&self) -> LocalFuture<Result<Vec<BundledPreset>, ServiceError>>;
}

/// The service calls the Update screen needs.
pub trait UpdatePort: 'static {
    /// Detected Proton installs under the backend's default Steam root.
    fn list_proton_installs(&self) -> LocalFuture<Result<Vec<ProtonInstallOption>, ServiceError>>;
    /// Saved profile names, loaded and filtered to `proton_run`; a profile
    /// that fails to load is counted, not fatal.
    fn list_profiles(&self) -> LocalFuture<Result<UpdateProfileList, ServiceError>>;
    /// The runtime paths and cover source of one profile.
    fn load_profile(&self, name: String) -> LocalFuture<Result<UpdateProfileSource, ServiceError>>;
    /// Validates without provisioning or spawning.
    fn validate(&self, request: UpdateGameForm) -> LocalFuture<UpdateValidationOutcome>;
    /// Starts one owner-scoped supervised updater run.
    fn start(
        &self,
        request: UpdateGameForm,
    ) -> LocalFuture<Result<StartedUpdater, UpdateStartError>>;
    /// Cancels only this native window's update.
    fn cancel(&self) -> LocalFuture<()>;
}
