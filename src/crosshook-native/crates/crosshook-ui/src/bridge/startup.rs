//! Startup in the order the bootstrap contract requires:
//! Phase A (`pre_runtime`, with the renderer policy) → tokio runtime →
//! Phase B (`App::bootstrap`) → only then gpui's event loop (`crate::app`).
//!
//! [`Started`] can only come from [`start`], and `crate::app::run` consumes
//! it, so the event loop cannot start before bootstrap completed.

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use crosshook_app::bootstrap::{
    pre_runtime, BootstrapError, BootstrapOptions, InstanceBus, LoggingMode, PreRuntimeOptions,
    PrefixJournalRecovery, StoreRoots, UmuRefresh,
};
use crosshook_app::App;
use crosshook_core::platform::trace;

use super::renderer_policy::{read_startup_prefs_defaults, StartupEnvPolicy, StartupUi};
use super::runtime;
use super::session::{shutdown_app, Session};
use super::ui_flush::flush_ui_writers;
use crate::platform::cli::CliArgs;
use crate::platform::logging;
use crate::platform::renderer::RendererPlan;

/// Trace mark recorded once the shell's single-threaded platform setup ran.
pub const PLATFORM_DONE_MARK: &str = "ui:platform:done";
/// Trace mark recorded once Phase B returned.
pub const BOOTSTRAP_DONE_MARK: &str = "ui:bootstrap:done";
/// How long the runtime may take to wind down after the app shut down.
const RUNTIME_SHUTDOWN_GRACE: Duration = Duration::from_secs(1);

/// Phase B choices for [`start`].
pub struct StartOptions {
    bootstrap: BootstrapOptions,
}

impl StartOptions {
    /// Production: XDG stores, file logging, the session bus and every
    /// startup job.
    pub fn production() -> Self {
        Self {
            bootstrap: BootstrapOptions::new(),
        }
    }

    /// Explicit store roots, no logging, no session bus and no background
    /// network or recovery jobs (tests).
    pub fn isolated(config_dir: std::path::PathBuf, data_dir: std::path::PathBuf) -> Self {
        Self {
            bootstrap: BootstrapOptions::new()
                .with_store_roots(StoreRoots::Explicit {
                    config_dir,
                    data_dir,
                })
                .with_logging(LoggingMode::Skip)
                .with_umu_refresh(UmuRefresh::Skip {
                    reason: "isolated start",
                })
                .with_prefix_journal_recovery(PrefixJournalRecovery::Skip {
                    reason: "isolated start",
                })
                .with_instance_bus(InstanceBus::Skip {
                    reason: "isolated start",
                }),
        }
    }
}

/// Why startup stopped.
#[derive(Debug)]
pub enum StartError {
    /// Another CrossHook instance holds the single-instance lock.
    AlreadyRunning,
    /// Bootstrap failed; the message is safe to show (home paths redacted).
    Fatal(String),
}

/// A bootstrapped app and the runtime it borrows, ready for the event loop.
pub struct Started {
    session: Session,
    runtime: tokio::runtime::Runtime,
}

impl Started {
    /// Handle for gpui callbacks.
    pub fn session(&self) -> &Session {
        &self.session
    }

    /// Bounded shutdown after the event loop returned (a window close, Quit, or a
    /// termination signal): writes pending UI settings (at most
    /// [`super::ui_flush::UI_FLUSH_TIMEOUT`]) while it cancels and waits for jobs on a tokio
    /// worker, then stops the runtime so no thread outlives `main`. Returns whether every job
    /// finished in time.
    pub fn finish(self) -> bool {
        let Self { session, runtime } = self;
        let app = session.app().clone();
        let layout_writer = session.layout_writer().clone();
        let pane_writer = session.pane_writer().clone();
        let last_used_profile = session.last_used_profile().clone();
        drop(session);
        // Main thread, after gpui's event loop returned: nothing renders now.
        #[allow(clippy::disallowed_methods)]
        let finished = runtime
            .block_on(runtime.spawn(async move {
                let (_, finished) = tokio::join!(
                    flush_ui_writers(&layout_writer, &pane_writer, &last_used_profile),
                    shutdown_app(&app)
                );
                // A clean exit is not a renderer crash.
                let _ = tokio::task::spawn_blocking(super::renderer_breaker::disarm).await;
                finished
            }))
            .unwrap_or(false);
        runtime.shutdown_timeout(RUNTIME_SHUTDOWN_GRACE);
        finished
    }
}

/// Second launch: asks the running instance (Classic or native) to raise its
/// window. `Ok` is the message for exit status 0, `Err` for status 1. Call it
/// only after [`start`] returned [`StartError::AlreadyRunning`] (no runtime
/// exists yet). The running native window is raised by
/// [`super::activation`].
pub fn activate_running_instance() -> Result<&'static str, String> {
    crosshook_app::instance_lock::activate_second_launch()
}

/// Runs Phase A, then `before_threads`, then the runtime and Phase B. Must be
/// called on the main thread before any other thread exists.
///
/// `before_threads` is where the shell builds gpui's platform: on Linux its
/// constructor removes `XDG_ACTIVATION_TOKEN` and `WAYLAND_SOCKET` from the
/// environment and requires that no other thread exists yet.
pub fn start<T>(
    cli: &CliArgs,
    options: StartOptions,
    before_threads: impl FnOnce() -> T,
) -> Result<(Started, T), StartError> {
    let slot = Arc::new(OnceLock::new());
    let ui = Arc::new(OnceLock::new());
    let policy = StartupEnvPolicy::new(cli.renderer.clone(), Arc::clone(&slot), Arc::clone(&ui));
    let pre = pre_runtime(PreRuntimeOptions::new().with_env_policy(policy)).map_err(start_error)?;
    let platform = before_threads();
    trace::mark(PLATFORM_DONE_MARK);
    let runtime = runtime::build().map_err(|error| {
        StartError::Fatal(format!("could not start the async runtime: {error}"))
    })?;
    let bootstrap = options
        .bootstrap
        .with_runtime_handle(runtime.handle().clone());
    let (app, _report) = App::bootstrap(pre, bootstrap).map_err(start_error)?;
    trace::mark(BOOTSTRAP_DONE_MARK);
    logging::install();
    let mut plan = slot
        .get()
        .cloned()
        .expect("Phase A always runs the renderer policy");
    // Bootstrap succeeded: from here an early end is a renderer problem.
    super::renderer_breaker::arm(&mut plan);
    log_plan(&plan);
    if !cli.ignored.is_empty() {
        // Steam shortcuts and desktop launchers may append arguments. They can carry
        // paths and URLs, so the values are logged at debug only.
        tracing::warn!(
            count = cli.ignored.len(),
            "ignoring unknown command-line arguments"
        );
        tracing::debug!(arguments = ?cli.ignored, "ignored command-line arguments");
    }
    let ui = ui.get().cloned().unwrap_or_else(|| StartupUi {
        theme: Default::default(),
        high_contrast: Default::default(),
        reduced_motion: Default::default(),
        layout: read_startup_prefs_defaults(),
        window_size: None,
        palette_recent: Vec::new(),
        panes: Default::default(),
        controller: Default::default(),
    });
    let started = Started {
        session: Session::new(app, runtime.handle().clone(), Arc::new(plan), ui),
        runtime,
    };
    Ok((started, platform))
}

fn start_error(error: BootstrapError) -> StartError {
    match error {
        BootstrapError::AlreadyRunning => StartError::AlreadyRunning,
        other => {
            tracing::error!(error = %other, "CrossHook startup failed");
            StartError::Fatal(other.user_message())
        }
    }
}

/// A default plan for sessions that skip the renderer policy: the fixture
/// session (`test-support`) and tests.
#[cfg(any(test, feature = "test-support"))]
pub(super) fn missing_plan() -> RendererPlan {
    use crate::platform::renderer::{DecisionReason, Renderer, RequestSource};
    RendererPlan {
        renderer: Renderer::Auto,
        requested: Renderer::Auto,
        request_source: RequestSource::Default,
        source: RequestSource::Default,
        reason: DecisionReason::Preferred,
        gpu: Default::default(),
        notice_shown: None,
        attempted: None,
        fallback_reason: None,
        applied: Vec::new(),
        originals: Vec::new(),
        kept_explicit: Vec::new(),
        warnings: vec!["renderer policy did not run in Phase A".to_owned()],
    }
}

fn log_plan(plan: &RendererPlan) {
    for warning in &plan.warnings {
        tracing::warn!(%warning, "renderer override");
    }
    tracing::info!(
        renderer = %plan.renderer,
        requested = %plan.requested,
        source = plan.source.as_str(),
        reason = %plan.reason.describe(),
        applied = ?plan.applied,
        kept_explicit = ?plan.kept_explicit,
        fallback_reason = plan.fallback_reason.as_deref().unwrap_or(""),
        "renderer selected"
    );
    tracing::info!(gpu = %plan.gpu.report.trim_end().replace('\n', "; "), "gpu environment");
}
