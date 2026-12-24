//! Session registration, spawn, stream task and cancel consumer.
//!
//! Both entry points build a command, then hand it here. This module registers
//! the session before spawn, tees the child into its event stream, and starts
//! the one cancel consumer. It never signals the child.

use std::fs::File;
use std::io;

use crosshook_core::launch::{
    build_launch_hook_execution_context, run_pre_launch_hooks, session_profile_key_for_name,
    LaunchHookExecutionContext, LaunchRequest, LaunchSessionRegistry, SessionId, SessionKind,
    TeardownReason, WatchdogOutcome,
};
use crosshook_core::metadata::MetadataStore;
use tokio::process::{Child, Command};
use tokio::sync::{broadcast, oneshot};

use super::finalizer::{catch_registry, CascadeOnce, SessionGuard};
use super::gamescope::{choose_cancel_consumer, spawn_cancel_consumer};
use super::post_exit::PostExitHooks;
use super::prepare::Prepared;
use super::proton_watch::{proton_game_exe, watch_proton_game, ProtonWatch};
use super::steam_watch::{steam_game_exe, watch_steam_game, SteamWatch};
use super::streaming::stream_session;
use super::trainer::execution_request;
use super::types::{
    EventPublisher, InjectionLevel, InjectionLogData, InjectionSource, SessionContext,
};
use super::{run_blocking, LaunchEvents, LaunchService, LaunchSession, LaunchStartError};
use crate::presenter::display_path_tilde;
use crate::{AppError, AppErrorKind};

const TRAINER_UNSUPPORTED: &str =
    "DLL injection engine is not available; stored hook configuration was not applied.";

impl LaunchService {
    /// Runs pre-launch hooks, spawn, portal registration, and session streaming.
    ///
    /// The session is registered before spawn and removed again when spawn
    /// fails, without a history row. The GameMode portal is registered only
    /// after a successful spawn, right before the session task takes the
    /// guard and unregisters it at exit, so a start that fails earlier never
    /// leaves GameMode engaged. The stream task starts before the cancel
    /// consumer.
    /// Until the session task's guard owns the session, a
    /// [`RegistrationGuard`] deregisters it if this future is dropped (for
    /// example at the history-row await), so every registered session still
    /// gets one `SessionExited`.
    ///
    /// # Errors
    /// Hook-context preparation or process spawn failed. A trainer spawn
    /// failure includes the injection rows published before the process started.
    pub(super) async fn run_session(
        &self,
        prepared: Prepared,
        mut command: Command,
    ) -> Result<LaunchSession, LaunchStartError> {
        let Prepared {
            request,
            kind,
            execution_method,
            mut warnings,
            coexistence,
            log_path,
            log_file,
            gamescope,
        } = prepared;

        let (hook_context, hook_warnings) =
            prepare_and_run_pre_launch_hooks_blocking(&request, execution_method).await?;
        warnings.extend(hook_warnings);

        let watchdog_outcome = WatchdogOutcome::new();
        let profile_key = session_profile_key_for_name(request.profile_name.as_deref());
        let (session_id, cancel_rx) = register_session(&self.registry, kind, profile_key);
        // Subscribed now, so it sees every cancel the consumer below sees.
        let pending_cancels = cancel_rx.resubscribe();
        let registration = RegistrationGuard {
            registry: &self.registry,
            session_id,
            armed: true,
        };

        // Subscribed before spawn, so a presenter cannot miss the first event.
        let (publisher, mut events) = EventPublisher::channel(session_id);
        if kind == SessionKind::Trainer {
            publish_trainer(
                &publisher,
                request.profile_name.as_deref(),
                InjectionLevel::Info,
                InjectionSource::Trainer,
                "Trainer launch requested.",
                false,
            );
        }

        // The command is fully built: undo what the UI shell changed on its
        // own environment unless the command sets that variable itself.
        self.inherited_env.apply(&mut command);
        let child = match self.spawner.spawn(&mut command) {
            Ok(child) => child,
            Err(error) => {
                return Err(fail_spawn(
                    &self.registry,
                    kind,
                    execution_method,
                    error,
                    &publisher,
                    request.profile_name.as_deref(),
                    session_id,
                    &mut events,
                ));
            }
        };
        let child_pid = child.id();

        if kind == SessionKind::Trainer {
            publish_trainer(
                &publisher,
                request.profile_name.as_deref(),
                InjectionLevel::Info,
                InjectionSource::Trainer,
                "Trainer process started.",
                false,
            );
            publish_trainer(
                &publisher,
                request.profile_name.as_deref(),
                InjectionLevel::Warning,
                InjectionSource::Injection,
                TRAINER_UNSUPPORTED,
                true,
            );
        }

        #[cfg(test)]
        if let Some(gate) = &self.history_gate {
            let _permit = gate.acquire().await;
        }

        let operation_id = record_launch_started(
            &self.metadata,
            request.profile_name.as_deref(),
            execution_method,
            &display_path_tilde(&log_path.to_string_lossy()),
        )
        .await;

        // Registered only now: the child is running and no await is left
        // before the session task owns the guard and unregisters it at exit.
        let portal_guard = self.portal.register(&request, execution_method).await;

        // A Steam game outlives its helper child: the watch owns the cancel
        // channel and the end of the session.
        let steam_exe = steam_game_exe(&request, kind, execution_method);
        let (steam_handoff, handoff_rx) = match steam_exe {
            Some(_) => {
                let (tx, rx) = oneshot::channel();
                (Some(tx), Some(rx))
            }
            None => (None, None),
        };

        // A `proton_run` game can exit while Proton's wrapper child lingers
        // (a trainer keeps it alive): a watch beside the child ends the
        // session when the game itself is gone.
        // A gamescope game session is left out: its watchdog already tears
        // the compositor (the child) down when the game exits, and treats
        // the closed cancel channel of a deregistered session as a cancel.
        let consumer = choose_cancel_consumer(&gamescope, &request, kind, child_pid);
        let proton_exe = proton_game_exe(&request, kind, execution_method, &consumer);
        let cascade_once = CascadeOnce::default();
        let (game_watch_stop, game_watch_stopped) = match proton_exe {
            Some(_) => {
                let (tx, rx) = oneshot::channel();
                (Some(tx), Some(rx))
            }
            None => (None, None),
        };

        let ctx = SessionContext {
            session_id,
            kind,
            method: execution_method,
            profile_name: request.profile_name.clone(),
            steam_app_id: request.steam.app_id.clone(),
            steam_client_path: request.steam.steam_client_install_path.clone(),
            steam_compatdata_path: request.steam.compatdata_path.clone(),
            trainer_host_path: non_empty_trimmed(&request.trainer_host_path),
            log_path: log_path.clone(),
            operation_id,
            watchdog_outcome: watchdog_outcome.clone(),
            coexistence,
            post_exit_hooks: Some(PostExitHooks {
                hooks: request.post_exit_hooks.clone(),
                context: hook_context,
            }),
            hooks_follow_steam_game: self.hooks_follow_steam_game,
            portal_guard,
            metadata: self.metadata.clone(),
            registry: self.registry.clone(),
            steam_handoff,
            pending_cancels: Some(pending_cancels),
            cascade_once: cascade_once.clone(),
            game_watch_stop,
        };

        // Stream first, then the cancel consumer. Neither path kills.
        // The session task's guard owns deregistration from here on.
        registration.disarm();
        drop(spawn_session_task(ctx, child, log_file, publisher));
        if let (Some(exe_name), Some(stop)) = (proton_exe, game_watch_stopped) {
            let watch = ProtonWatch {
                session_id,
                exe_name,
                registry: self.registry.clone(),
                probe: self.probe.clone(),
                cascade: cascade_once,
            };
            tokio::spawn(watch_proton_game(watch, stop));
        }
        match (steam_exe, handoff_rx) {
            (Some(exe_name), Some(handoff)) => {
                let watch = SteamWatch {
                    session_id,
                    exe_name,
                    registry: self.registry.clone(),
                    outcome: watchdog_outcome,
                    probe: self.probe.clone(),
                };
                tokio::spawn(watch_steam_game(watch, cancel_rx, handoff));
            }
            _ => {
                events.cancel_consumer = Some(spawn_cancel_consumer(
                    consumer,
                    session_id,
                    watchdog_outcome,
                    cancel_rx,
                    self.background.clone(),
                ));
            }
        }

        Ok(LaunchSession {
            id: session_id,
            kind,
            warnings,
            log_path,
            events,
        })
    }
}

fn register_session(
    registry: &LaunchSessionRegistry,
    kind: SessionKind,
    profile_key: String,
) -> (SessionId, broadcast::Receiver<TeardownReason>) {
    match kind {
        SessionKind::Game => registry.register(kind, profile_key),
        SessionKind::Trainer => {
            let (session_id, cancel_rx, parent_id) = registry.register_and_link_to_parent_of_kind(
                kind,
                profile_key.clone(),
                SessionKind::Game,
            );
            match parent_id {
                Some(parent) => tracing::info!(
                    trainer_session = %session_id,
                    parent_session = %parent,
                    profile_key = %profile_key,
                    "launch session: trainer linked to game parent"
                ),
                None => tracing::debug!(
                    trainer_session = %session_id,
                    profile_key = %profile_key,
                    "launch session: trainer registered without parent game"
                ),
            }
            (session_id, cancel_rx)
        }
    }
}

fn fail_spawn(
    registry: &LaunchSessionRegistry,
    kind: SessionKind,
    execution_method: &str,
    error: io::Error,
    publisher: &EventPublisher,
    profile_name: Option<&str>,
    session_id: SessionId,
    events: &mut LaunchEvents,
) -> LaunchStartError {
    if kind == SessionKind::Trainer {
        publish_trainer(
            publisher,
            profile_name,
            InjectionLevel::Error,
            InjectionSource::Trainer,
            "Trainer launch failed before the trainer process started.",
            false,
        );
    }
    registry.deregister_with_exit(session_id, None, None);
    let message = match kind {
        SessionKind::Game => format!("failed to launch helper: {error}"),
        SessionKind::Trainer => {
            format!("failed to launch trainer (method={execution_method}): {error}")
        }
    };
    LaunchStartError {
        error: AppError::new(AppErrorKind::Io, message),
        events: events.drain_ready(),
    }
}

fn publish_trainer(
    publisher: &EventPublisher,
    profile_name: Option<&str>,
    level: InjectionLevel,
    source: InjectionSource,
    message: &str,
    unsupported_runtime: bool,
) {
    publisher.injection(InjectionLogData::new(
        profile_name,
        SessionKind::Trainer,
        level,
        source,
        message,
        unsupported_runtime,
    ));
}

async fn prepare_and_run_pre_launch_hooks_blocking(
    request: &LaunchRequest,
    execution_method: &'static str,
) -> Result<
    (
        LaunchHookExecutionContext,
        Vec<crosshook_core::launch::LaunchValidationIssue>,
    ),
    AppError,
> {
    let hook_request = execution_request(request, execution_method).into_owned();
    let hooks = request.pre_launch_hooks.clone();
    run_blocking(move || {
        let context = build_launch_hook_execution_context(&hook_request).map_err(|error| {
            AppError::new(
                AppErrorKind::Io,
                format!("failed to prepare launch hook context: {error}"),
            )
        })?;
        let warnings = run_pre_launch_hooks(&hooks, &context);
        Ok((context, warnings))
    })
    .await
}

/// Writes the start row only after a successful spawn. A store or task
/// failure is logged and yields no operation id, so the launch still proceeds.
async fn record_launch_started(
    metadata: &MetadataStore,
    profile_name: Option<&str>,
    method: &'static str,
    log_path: &str,
) -> Option<String> {
    let metadata = metadata.clone();
    let profile_name = profile_name.map(str::to_owned);
    let log_path = log_path.to_owned();
    let recorded = run_blocking(move || {
        match metadata.record_launch_started(profile_name.as_deref(), method, Some(&log_path)) {
            Ok(operation_id) => Ok(operation_id),
            Err(error) => {
                tracing::warn!(%error, "record_launch_started failed");
                Ok(String::new())
            }
        }
    })
    .await;

    match recorded {
        Ok(operation_id) if !operation_id.is_empty() => Some(operation_id),
        Ok(_) => None,
        Err(error) => {
            tracing::warn!(%error, "metadata spawn_blocking join failed");
            None
        }
    }
}

fn non_empty_trimmed(path: &str) -> Option<String> {
    let path = path.trim();
    if path.is_empty() {
        None
    } else {
        Some(path.to_string())
    }
}

/// Deregisters a just-registered session (no exit status) when dropped while
/// armed: `run_session` returned early or its future was cancelled before
/// the session task's [`SessionGuard`] took over. Spawn failure deregisters
/// explicitly first, so this drop is then a silent no-op.
struct RegistrationGuard<'a> {
    registry: &'a LaunchSessionRegistry,
    session_id: SessionId,
    armed: bool,
}

impl RegistrationGuard<'_> {
    /// Hands deregistration over to the session task's guard.
    fn disarm(mut self) {
        self.armed = false;
    }
}

impl Drop for RegistrationGuard<'_> {
    fn drop(&mut self) {
        if self.armed {
            catch_registry(|| self.registry.deregister(self.session_id));
        }
    }
}

pub(super) fn spawn_session_task(
    ctx: SessionContext,
    child: Child,
    log_file: File,
    publisher: EventPublisher,
) -> tokio::task::JoinHandle<()> {
    let log_path = ctx.log_path.clone();
    // The guard is built before the spawn: if the task is dropped before it
    // is first polled, `Drop` still tears the session down.
    let guard = SessionGuard::new(ctx, publisher.clone());
    tokio::spawn(async move {
        let status = stream_session(child, &log_path, &log_file, &publisher).await;
        guard.finish(status).await;
    })
}
