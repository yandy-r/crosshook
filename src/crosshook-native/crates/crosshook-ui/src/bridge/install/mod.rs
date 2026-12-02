//! Install & Run service ports. PR 1 exposes the ad-hoc Run EXE/MSI flow;
//! Install and Update join the same route in the next PR.
//!
//! [`RunFeed`] is handle-first: it wraps the `ProcessRun` returned by
//! `RunExecutableService::start`, already subscribed before the child can
//! exit. Its terminal event carries the typed exit code or signal after the
//! service's final log drain. Views keep one feed per `run_id`; nothing polls
//! or re-enacts Classic's complete-before-invoke workaround.

use crosshook_view_model::install::{
    RunCompletion, RunExecutableForm, RunResult, RunStartError, RunValidationOutcome,
};
use crosshook_view_model::launch::LaunchPreview;
use crosshook_view_model::profile::editor::ProtonInstallOption;
use crosshook_view_model::ServiceError;
use futures_util::stream::LocalBoxStream;

use super::call::{EventSource, LocalFuture};
use super::streams::LogUpdate;

mod app;
mod host;
#[cfg(all(test, feature = "test-support"))]
mod integration;

pub use app::AppInstall;
pub use host::install_host;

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
