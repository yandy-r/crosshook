//! Launch flows (M2-07): the service calls behind the launch panel and the dependency gate.
//!
//! [`LaunchPort`] runs the launch panel's effects (offline readiness, validation, start,
//! reset, the registry snapshot) and [`DepGatePort`] the gate's (repair status, dependency
//! status, install, repair). [`AppLaunch`] is the production port for both, over
//! `crosshook-app`'s `LaunchService` and `PrefixDepsService`; simulator tests inject fakes.
//!
//! - **One launch path.** Every game and trainer launch goes through
//!   `LaunchService::start_game` / `start_trainer`, so trainer parity, session registration,
//!   the gamescope watchdog, the `cancel_linked_children` cascade and the history finalizer are
//!   the service's, exactly as for Classic. The UI has no kill path: reset calls
//!   `LaunchService::reset_sessions`, which cancels only the sessions this process's registry
//!   holds for the profile.
//! - **Handle-first streams.** A started launch returns its session's event stream, subscribed
//!   before the child spawned ([`SessionFeed`]); a started install returns its job's stream
//!   ([`InstallFeed`]), which ends with the install's completion. Nothing polls.
//! - **Sanitized text.** Errors reach the UI as `ServiceError`s or the service's sanitized
//!   start-error text; no path, env value or raw stderr is logged here.

use crosshook_view_model::launch::{
    CommandToken, DependencyStatus, GateScope, InstallCompletion, LaunchAction, LaunchContext,
    LaunchPreview, LaunchWarning, PipelineProfile, RepairStatus, ValidationOutcome,
};
use crosshook_view_model::library::{RunningSession, SessionId};
use crosshook_view_model::ServiceError;
use futures_util::stream::{LocalBoxStream, StreamExt as _};

use super::call::{EventSource, LocalFuture};
use super::streams::{LogUpdate, SessionUpdate};

mod app;
mod host;

pub use app::AppLaunch;
pub use host::launch_host;

/// What a profile launches: the panel's context, the pipeline inputs and the gate's scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchTarget {
    /// Profile, resolved method and whether a request can be built.
    pub context: LaunchContext,
    /// Tier-1 profile fields of the pipeline.
    pub pipeline: PipelineProfile,
    /// Prefix and packages the dependency gate checks.
    pub gate: GateScope,
}

/// A dry-run: the preview and its highlighted command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DryRun {
    /// The resolved command, environment and wrapper chain.
    pub preview: LaunchPreview,
    /// The highlighted command (core's `highlight_launch_preview`, Classic's `commandTokens`).
    pub command: Vec<CommandToken>,
}

/// A launch session's event stream, subscribed before the child spawned. `Exited` is last.
pub struct SessionFeed(LocalBoxStream<'static, SessionUpdate>);

impl SessionFeed {
    /// Wraps any stream of session updates (the app's broadcast, or a test channel).
    pub fn new(stream: LocalBoxStream<'static, SessionUpdate>) -> Self {
        Self(stream)
    }
}

impl EventSource for SessionFeed {
    type Item = SessionUpdate;

    async fn next(&mut self) -> Option<SessionUpdate> {
        self.0.next().await
    }
}

/// A started game or trainer launch.
pub struct StartedLaunch {
    /// The registry id of the new session.
    pub session: SessionId,
    /// Its event stream.
    pub feed: SessionFeed,
    /// Advisories collected before the spawn (low disk, offline, trainer hash, mods).
    pub warnings: Vec<LaunchWarning>,
}

/// The service calls the launch panel needs.
pub trait LaunchPort: 'static {
    /// The launch target of profile `name`: method, pipeline fields and gate scope (with the
    /// `auto_install_prefix_deps` setting).
    fn load_target(&self, name: String) -> LocalFuture<Result<LaunchTarget, ServiceError>>;
    /// The profile's offline-readiness blocking reasons (empty when ready).
    fn offline_readiness(&self, name: String) -> LocalFuture<Result<Vec<String>, ServiceError>>;
    /// Validates the game-only or trainer-only request.
    fn validate(&self, name: String, action: LaunchAction) -> LocalFuture<ValidationOutcome>;
    /// Starts the game or the trainer through the launch service. The error is the service's
    /// sanitized message.
    fn start(
        &self,
        name: String,
        action: LaunchAction,
    ) -> LocalFuture<Result<StartedLaunch, String>>;
    /// The dry-run preview of the profile's full launch request (Classic's Dry-run): the
    /// resolved command, environment and wrapper chain. Spawns nothing.
    fn preview(&self, name: String) -> LocalFuture<Result<DryRun, ServiceError>>;
    /// Cancels the sessions this process registered for the profile; returns how many.
    fn reset_sessions(&self, name: String) -> LocalFuture<Result<usize, ServiceError>>;
    /// Live sessions and the registry `seq` they reflect.
    fn running_sessions(&self) -> LocalFuture<Result<(Vec<RunningSession>, u64), ServiceError>>;
}

/// One event of a dependency install. `Completed` is last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallUpdate {
    /// Install tool output.
    Log(LogUpdate),
    /// The install ended (succeeded, failed or cancelled), with the prefix restore result.
    Completed(InstallCompletion),
}

/// A dependency install's event stream, subscribed when the job started.
pub struct InstallFeed {
    job_id: String,
    updates: LocalBoxStream<'static, InstallUpdate>,
}

impl InstallFeed {
    /// Wraps any stream of install updates.
    pub fn new(job_id: String, updates: LocalBoxStream<'static, InstallUpdate>) -> Self {
        Self { job_id, updates }
    }

    /// Registry ID of the install that owns this feed.
    pub fn job_id(&self) -> &str {
        &self.job_id
    }
}

impl EventSource for InstallFeed {
    type Item = InstallUpdate;

    async fn next(&mut self) -> Option<InstallUpdate> {
        self.updates.next().await
    }
}

/// The service calls the dependency gate needs (`PrefixDepsService`).
pub trait DepGatePort: 'static {
    /// The prefix's Windows-version repair status, naming the Proton build a
    /// repair from `profile` would use.
    fn repair_status(
        &self,
        profile: String,
        prefix: String,
    ) -> LocalFuture<Result<RepairStatus, ServiceError>>;
    /// The stored dependency status of the profile's prefix.
    fn dependency_status(
        &self,
        profile: String,
        prefix: String,
    ) -> LocalFuture<Result<Vec<DependencyStatus>, ServiceError>>;
    /// Starts installing `packages`: `Conflict` while another job holds the prefix,
    /// `Unavailable` offline or without a tool.
    fn start_install(
        &self,
        profile: String,
        prefix: String,
        packages: Vec<String>,
    ) -> LocalFuture<Result<InstallFeed, ServiceError>>;
    /// Repairs the prefix's Windows version, asked for by `profile` (whose
    /// Proton a winetricks row uses when the prefix's own builds are gone).
    fn repair(
        &self,
        profile: String,
        prefix: String,
    ) -> LocalFuture<Result<RepairStatus, ServiceError>>;
}

/// Why a dependency install did not start, classified from the service's error so the UI can
/// show a fixed, path-free text (the service's own messages can name the prefix).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallRefusal {
    /// Another job holds the prefix (`Conflict`).
    Busy,
    /// The prefix needs its Windows-version repair first.
    RepairRequired,
    /// Offline mode is on.
    Offline,
    /// No winetricks or protontricks binary is available.
    NoTool,
    /// winetricks has no usable Proton build: the profile's Proton path is
    /// empty or names a build without `wine` and `wineserver`.
    NoProtonBuild,
    /// Anything else.
    Other,
}

/// Classifies an install-start error against `PrefixDepsService`'s messages.
pub fn install_refusal(error: &ServiceError) -> InstallRefusal {
    use crosshook_app::services::prefix_deps::{
        MSG_NO_TOOL_CHECK, MSG_NO_TOOL_INSTALL, MSG_OFFLINE, MSG_REPAIR_REQUIRED,
    };
    use crosshook_view_model::ServiceErrorKind as K;
    match error.kind {
        K::Conflict if error.message == MSG_REPAIR_REQUIRED => InstallRefusal::RepairRequired,
        K::Conflict => InstallRefusal::Busy,
        K::Unavailable if error.message == MSG_OFFLINE => InstallRefusal::Offline,
        K::Unavailable
            if error.message == MSG_NO_TOOL_INSTALL || error.message == MSG_NO_TOOL_CHECK =>
        {
            InstallRefusal::NoTool
        }
        K::Validation {
            field: "proton_path",
        } => InstallRefusal::NoProtonBuild,
        _ => InstallRefusal::Other,
    }
}

#[cfg(test)]
mod tests;
