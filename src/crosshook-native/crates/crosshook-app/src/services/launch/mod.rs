//! Launch pipeline service: validation, spawn, log streaming and session
//! finalization for game and trainer launches, independent of any UI toolkit.
//!
//! [`LaunchService::start_game`] and [`LaunchService::start_trainer`] return a
//! [`LaunchSession`] whose [`LaunchEvents`] stream was subscribed before the
//! child was spawned. Presenters relay the events; they never see the log
//! file, the registry or the finalizer.
//!
//! Module ownership (one file per slice, each under 500 lines):
//! `gamescope` predicate and watchdog choice, `warnings`/`portal`/`diagnostics`
//! helpers, `streaming` stdio tee, `snapshot` post-exit effects, `finalizer`
//! drop-safe wrap-up, `post_exit` the session's post-exit hooks, `queries`
//! read-only commands, `sessions` running-session events and snapshot,
//! `steam_watch` Steam game exit watch, `proton_watch` `proton_run` game exit
//! watch, `external` games started outside CrossHook
//! (Steam `registry.vdf` inotify watch), `prepare`/`run`
//! shared start path, `game`/`trainer` builder dispatch, `cli` the CLI's
//! construction (log name and `--scripts-dir`).

mod cli;
mod diagnostics;
mod external;
mod finalizer;
mod game;
mod gamescope;
mod portal;
mod post_exit;
mod prepare;
mod proton_watch;
mod queries;
mod run;
mod sessions;
mod snapshot;
mod spawner;
mod steam_watch;
mod streaming;
mod trainer;
mod types;
mod warnings;

#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::Arc;

use crosshook_core::launch::optimizations::is_command_available;
use crosshook_core::launch::{CommandProbe, LaunchSessionRegistry};
use crosshook_core::metadata::MetadataStore;
#[cfg(test)]
use crosshook_core::platform::inherited_env::InheritedEnvRestore;
use crosshook_core::profile::ProfileStore;
use crosshook_core::runtime_helpers::{self, HelperRoots, RuntimeHelper};
use crosshook_core::settings::SettingsStore;

use super::BackgroundGrantHolder;
use crate::events::EventBus;
use crate::jobs::LogDir;
use crate::{AppError, AppErrorKind};
use portal::{GameModePortal, PortalRegistrar};
use sessions::session_observer;
use steam_watch::{default_probe, ProcessProbe};

pub use cli::CliLaunchOptions;
pub(crate) use external::RegistryVdfSource;
pub use gamescope::{gamescope_required, pid_capture_required};
pub use sessions::{RunningSession, RunningSessions};
pub(crate) use spawner::{ProcessSpawner, TokioSpawner};
pub(crate) use types::LaunchEnv;
pub use types::{
    InjectionLevel, InjectionLogData, InjectionSource, LaunchEvent, LaunchEvents, LaunchSession,
    LaunchStartError, SessionEnd, LAUNCH_EVENT_CAPACITY,
};

pub(super) use crate::services::run_blocking;

/// Where the service looks for the Steam runtime helper scripts.
#[derive(Debug, Clone)]
pub(crate) enum HelperSource {
    /// Roots detected for the current process (production).
    Detect,
    /// The one directory named by the CLI's `--scripts-dir`, with no fallback
    /// to the detected roots. Only [`LaunchService::for_cli`] sets it.
    Directory(PathBuf),
    /// Fixed roots, so tests never depend on the install layout.
    #[cfg(test)]
    Roots(HelperRoots),
}

/// Which [`InheritedEnvRestore`](crosshook_core::platform::inherited_env::InheritedEnvRestore)
/// the service applies to every game and trainer command before spawn
/// (YAN-2521).
#[derive(Debug, Clone)]
pub(crate) enum InheritedEnvSource {
    /// The process-wide record a UI shell installed, if any (production).
    Installed,
    /// A fixed record, so tests never touch the process-wide one.
    #[cfg(test)]
    Fixed(InheritedEnvRestore),
}

impl InheritedEnvSource {
    /// Restores the recorded variables on `command` (explicit values win).
    fn apply(&self, command: &mut tokio::process::Command) {
        match self {
            Self::Installed => {
                crosshook_core::platform::inherited_env::restore_inherited_env(command);
            }
            #[cfg(test)]
            Self::Fixed(restore) => restore.apply(command),
        }
    }
}

/// Async application service owning the launch pipeline.
///
/// Clones share the stores, the session registry and the spawner. The service
/// holds no toolkit handle: presenters pass requests in and relay the returned
/// event streams.
#[derive(Clone)]
pub struct LaunchService {
    profiles: ProfileStore,
    settings: SettingsStore,
    metadata: MetadataStore,
    /// Holds the UMU GAMEID lookup cache. The same store as `metadata`, except
    /// when [`LaunchService::for_cli`] turns off profile records.
    umu_cache: MetadataStore,
    registry: Arc<LaunchSessionRegistry>,
    /// Game-executable probe of the Steam and `proton_run` game watches
    /// (test seam).
    probe: ProcessProbe,
    background: Option<Arc<BackgroundGrantHolder>>,
    spawner: Arc<dyn ProcessSpawner>,
    /// Registers a spawned session with the GameMode portal (test seam).
    portal: Arc<dyn PortalRegistrar>,
    helpers: HelperSource,
    /// Variables this process changed on itself that games and trainers
    /// must not inherit.
    inherited_env: InheritedEnvSource,
    env: Option<LaunchEnv>,
    /// Whether a host tool is installed, for the launch gate's gamescope
    /// binary check (test seam).
    command_probe: CommandProbe,
    /// Where [`LogDir::create_log_file`] creates the session log: the
    /// private directory resolved at bootstrap. Tests pass a tempdir-backed
    /// one so no test touches the real runtime or state directory.
    log_dir: LogDir,
    /// Fixed `(prefix, slug)` of the session log name, or `None` for the
    /// kind-based prefix and the request's slug. Only
    /// [`LaunchService::for_cli`] sets it.
    log_name: Option<(&'static str, String)>,
    /// Whether a Steam game's post-exit hooks wait for the game to exit. Only
    /// [`LaunchService::for_cli`] turns it off: the CLI process ends when the
    /// launch helper does, so hooks left to the watch would never run.
    hooks_follow_steam_game: bool,
    /// Awaited by [`LaunchService::run_session`] right before the history-row
    /// write, after the session is registered (test seam). A semaphore with
    /// no permits parks every start there until the test drops it.
    #[cfg(test)]
    history_gate: Option<Arc<tokio::sync::Semaphore>>,
}

impl LaunchService {
    /// Builds the service over the shared stores. `events` is the app bus
    /// that receives [`AppEvent::SessionStarted`](crate::AppEvent::SessionStarted)
    /// / [`AppEvent::SessionExited`](crate::AppEvent::SessionExited) for every
    /// registry change. `background` is the Background-portal grant holder the
    /// gamescope watchdog waits on, if any. `log_dir` is the private directory
    /// session logs are created in. Production defaults: [`TokioSpawner`],
    /// detected helper roots and a detected [`LaunchEnv`].
    pub fn new(
        profiles: ProfileStore,
        settings: SettingsStore,
        metadata: MetadataStore,
        events: EventBus,
        background: Option<Arc<BackgroundGrantHolder>>,
        log_dir: LogDir,
    ) -> Self {
        Self {
            profiles,
            settings,
            umu_cache: metadata.clone(),
            metadata,
            registry: Arc::new(LaunchSessionRegistry::with_observer(session_observer(
                events,
            ))),
            probe: default_probe(),
            background,
            spawner: Arc::new(TokioSpawner),
            portal: Arc::new(GameModePortal),
            helpers: HelperSource::Detect,
            inherited_env: InheritedEnvSource::Installed,
            env: None,
            command_probe: is_command_available,
            log_dir,
            log_name: None,
            hooks_follow_steam_game: true,
            #[cfg(test)]
            history_gate: None,
        }
    }

    /// Replaces the game watches' process probe (test seam).
    #[cfg(test)]
    #[must_use]
    pub(super) fn with_probe(mut self, probe: ProcessProbe) -> Self {
        self.probe = probe;
        self
    }

    /// Replaces the process spawner (test seam).
    #[cfg(test)]
    #[must_use]
    pub fn with_spawner(mut self, spawner: Arc<dyn ProcessSpawner>) -> Self {
        self.spawner = spawner;
        self
    }

    /// Replaces the GameMode portal registrar (test seam).
    #[cfg(test)]
    #[must_use]
    pub(super) fn with_portal(mut self, portal: Arc<dyn PortalRegistrar>) -> Self {
        self.portal = portal;
        self
    }

    /// Fixes the host facts instead of detecting them (test seam).
    #[cfg(test)]
    #[must_use]
    pub fn with_env(mut self, env: LaunchEnv) -> Self {
        self.env = Some(env);
        self
    }

    /// Replaces where runtime helpers are resolved from (test seam).
    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_helper_source(mut self, helpers: HelperSource) -> Self {
        self.helpers = helpers;
        self
    }

    /// Parks every start on `gate` right before the history-row write
    /// (test seam).
    #[cfg(test)]
    #[must_use]
    pub(super) fn with_history_gate(mut self, gate: Arc<tokio::sync::Semaphore>) -> Self {
        self.history_gate = Some(gate);
        self
    }

    /// Replaces the host-tool probe of the launch gate (test seam).
    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_command_probe(mut self, command_probe: CommandProbe) -> Self {
        self.command_probe = command_probe;
        self
    }

    /// Replaces the inherited-environment record (test seam).
    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_inherited_env(mut self, inherited_env: InheritedEnvSource) -> Self {
        self.inherited_env = inherited_env;
        self
    }

    /// Resolves a runtime helper script from the given [`HelperSource`].
    ///
    /// Separated from `&self` so callers can run filesystem probing inside
    /// [`run_blocking`] without holding a borrow across the blocking boundary.
    ///
    /// # Errors
    /// [`AppErrorKind::Unavailable`] when no candidate location holds an
    /// acceptable helper.
    pub(super) fn resolve_helper_with(
        helpers: &HelperSource,
        helper: RuntimeHelper,
    ) -> Result<PathBuf, AppError> {
        let resolved = match helpers {
            HelperSource::Detect => runtime_helpers::resolve(helper),
            // `dev_dir` is the single-candidate root: exactly `<dir>/<helper>`,
            // always behind the core trust check.
            HelperSource::Directory(dir) => runtime_helpers::resolve_with(
                &HelperRoots {
                    dev_dir: Some(dir.clone()),
                    ..HelperRoots::default()
                },
                helper,
            ),
            #[cfg(test)]
            HelperSource::Roots(roots) => runtime_helpers::resolve_with(roots, helper),
        };
        resolved.map_err(|error| AppError::new(AppErrorKind::Unavailable, error.to_string()))
    }

    /// The session registry shared by every launch of this service.
    #[cfg(test)]
    pub(super) fn registry(&self) -> &Arc<LaunchSessionRegistry> {
        &self.registry
    }
}

// Presenters share the service across threads (Tauri `.manage()` requires
// `Send + Sync`); this fires at compile time if a field loses either bound.
static_assertions::assert_impl_all!(LaunchService: Send, Sync);
