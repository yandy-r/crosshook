//! Drop-safe session finalizer (`SessionGuard`) and the D5 step order.
//!
//! [`SessionGuard::finish`] publishes diagnostics and the trainer injection
//! wrap-up before `Exited`, then cascades, runs post-exit hooks, deregisters
//! (with the child's exit code and signal), and unregisters the portal. A
//! Steam game session whose helper exited successfully or was killed by a
//! signal hands its deregister step to the Steam game watch instead, because
//! the game may outlive the helper child, together with the linked-trainer
//! cascade (the helper's exit is not the game's exit); a helper with a
//! non-zero exit code or no status cascades and deregisters here with its
//! real status. If the session task
//! panics or is dropped first, [`Drop`] still runs the teardown steps that
//! had not finished (`Exited`, cascade, hooks, deregister without an exit
//! status, portal). Earlier steps are not replayed, and `Exited` is
//! published at most once.

use std::os::unix::process::ExitStatusExt;
use std::panic::AssertUnwindSafe;
use std::process::ExitStatus;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crosshook_core::launch::diagnostics::{FailureMode, MAX_LOG_TAIL_BYTES};
use crosshook_core::launch::{
    analyze, run_post_exit_hooks, should_surface_report, DiagnosticReport,
    LaunchHookExecutionContext, LaunchSessionRegistry, SessionId, SessionKind, TeardownReason,
};
use crosshook_core::profile::LaunchHook;
use tokio::runtime::Handle;
use tokio::sync::broadcast::error::TryRecvError;

use super::diagnostics::{
    apply_teardown_override, diagnostic_method_for_log, read_log_tail, sanitize_diagnostic_report,
};
use super::run_blocking;
use super::snapshot::record_success_effects;
use super::steam_watch::{APPEAR_TIMEOUT, SIGNALLED_APPEAR_TIMEOUT};
use super::types::{
    EventPublisher, InjectionLevel, InjectionLogData, InjectionSource, SessionContext,
};
use crate::presenter::display_path_tilde;

/// Owns one session's post-exit work and finishes it on drop.
///
/// The session task holds the guard from its first line. [`Self::finish`]
/// runs the full sequence; unwinding or dropping the task early still runs
/// the remaining teardown steps.
pub(super) struct SessionGuard {
    ctx: SessionContext,
    publisher: EventPublisher,
    exited: bool,
    cascaded: bool,
    hooks_ran: bool,
    deregistered: bool,
    portal_unregistered: bool,
}

impl SessionGuard {
    pub(super) fn new(ctx: SessionContext, publisher: EventPublisher) -> Self {
        Self {
            ctx,
            publisher,
            exited: false,
            cascaded: false,
            hooks_ran: false,
            deregistered: false,
            portal_unregistered: false,
        }
    }

    /// Runs finalizer steps 1–13. `status` is the child exit status, or
    /// `None` when the process could not be waited on.
    pub(super) async fn finish(mut self, status: Option<ExitStatus>) {
        // The child exited: this guard ends the session from here on, so a
        // `proton_run` game watch stands down.
        drop(self.ctx.game_watch_stop.take());
        let exit_code = status.as_ref().and_then(ExitStatus::code);
        let signal = status.as_ref().and_then(ExitStatusExt::signal);
        self.record_pending_cancels();
        let (report, user_reset) = self.build_report(status).await;

        self.record_finished(exit_code, signal, &report).await;
        if self.success_effects_apply(&report) {
            record_success_effects(&self.ctx).await;
        }
        if should_surface_report(&report) && !user_reset {
            self.publisher.diagnostic(report.clone());
        }
        self.publish_trainer_wrap_up(&report, user_reset);
        self.publish_exited(exit_code, signal);
        let appear_window = self.steam_appear_window(exit_code, signal);
        if appear_window.is_none() {
            self.cascade();
        }
        self.run_hooks().await;
        self.deregister(appear_window, exit_code, signal);
        self.unregister_portal().await;
    }

    /// Records cancel reasons already sent but not yet seen by the session's
    /// cancel consumer, so a reset sent just before the child exited is in
    /// the report even when that consumer task has not run yet.
    fn record_pending_cancels(&mut self) {
        let Some(pending) = self.ctx.pending_cancels.as_mut() else {
            return;
        };
        loop {
            match pending.try_recv() {
                Ok(reason) => self.ctx.watchdog_outcome.record_reason(reason),
                Err(TryRecvError::Lagged(_)) => {}
                Err(TryRecvError::Empty | TryRecvError::Closed) => return,
            }
        }
    }

    /// The report, and whether the watchdog had ended the session because the
    /// user reset it (an end the user asked for, so it is not surfaced as a
    /// failure). The watchdog can still mark the outcome later, so both are
    /// decided here, once, and every later step agrees with the stored report.
    async fn build_report(&self, status: Option<ExitStatus>) -> (DiagnosticReport, bool) {
        let log_tail = read_log_tail(&self.ctx.log_path, MAX_LOG_TAIL_BYTES).await;
        let method = diagnostic_method_for_log(self.ctx.method, &log_tail);
        let mut report = analyze(status, &log_tail, method);
        report.log_tail_path = Some(display_path_tilde(&self.ctx.log_path.to_string_lossy()));
        let mut report = sanitize_diagnostic_report(report);

        let killed = self.ctx.watchdog_outcome.was_killed();
        let reason = self.ctx.watchdog_outcome.reason();
        if killed {
            self.publisher.gamescope_cleaned_up();
            apply_teardown_override(&mut report, self.ctx.kind, reason);
        }

        report.teardown_reason = reason.or(Some(TeardownReason::NaturalExit));
        report.coexistence_advisories = self.ctx.coexistence.clone();
        let user_reset = killed && reason == Some(TeardownReason::UserRequest);
        (report, user_reset)
    }

    fn success_effects_apply(&self, report: &DiagnosticReport) -> bool {
        self.ctx.profile_name.is_some()
            && matches!(
                report.exit_info.failure_mode,
                FailureMode::CleanExit | FailureMode::Indeterminate
            )
    }

    /// History keeps the raw exit code and signal. The outcome column follows
    /// the report, including a gamescope teardown override.
    async fn record_finished(
        &self,
        exit_code: Option<i32>,
        signal: Option<i32>,
        report: &DiagnosticReport,
    ) {
        let Some(operation_id) = self.ctx.operation_id.clone() else {
            return;
        };
        let metadata = self.ctx.metadata.clone();
        let report = report.clone();
        let operation_for_log = operation_id.clone();
        let joined = run_blocking(move || {
            if let Err(error) =
                metadata.record_launch_finished(&operation_id, exit_code, signal, &report)
            {
                tracing::warn!(
                    %error,
                    operation_id = %operation_id,
                    "record_launch_finished failed"
                );
            }
            Ok(())
        })
        .await;
        if let Err(error) = joined {
            tracing::warn!(
                %error,
                operation_id = %operation_for_log,
                "record_launch_finished join failed"
            );
        }
    }

    fn publish_trainer_wrap_up(&self, report: &DiagnosticReport, user_reset: bool) {
        if self.ctx.kind != SessionKind::Trainer {
            return;
        }
        let profile = self.ctx.profile_name.as_deref();
        let kind = self.ctx.kind;
        if report
            .teardown_reason
            .is_some_and(|reason| reason != TeardownReason::NaturalExit)
        {
            self.publisher.injection(InjectionLogData::new(
                profile,
                kind,
                InjectionLevel::Warning,
                InjectionSource::Runtime,
                "Trainer session teardown was recorded.",
                false,
            ));
        }

        // Apart from a user reset, the outcome follows the failure mode alone:
        // a clean exit after a gamescope cleanup or a parent cascade is still
        // a completed launch, and the teardown itself is reported by the
        // warning above.
        let (level, source, message) = if user_reset {
            (
                InjectionLevel::Warning,
                InjectionSource::Runtime,
                "Trainer launch was reset by the user.",
            )
        } else if report.exit_info.failure_mode == FailureMode::CleanExit {
            (
                InjectionLevel::Info,
                InjectionSource::Trainer,
                "Trainer launch completed.",
            )
        } else if report.exit_info.failure_mode == FailureMode::Indeterminate {
            (
                InjectionLevel::Warning,
                InjectionSource::Runtime,
                "Trainer launch outcome is indeterminate.",
            )
        } else {
            (
                InjectionLevel::Error,
                InjectionSource::Trainer,
                "Trainer launch ended with diagnostics.",
            )
        };
        self.publisher.injection(InjectionLogData::new(
            profile, kind, level, source, message, false,
        ));
    }

    fn publish_exited(&mut self, code: Option<i32>, signal: Option<i32>) {
        if self.exited {
            return;
        }
        self.exited = true;
        self.publisher.exited(code, signal);
    }

    fn cascade(&mut self) {
        if self.cascaded {
            return;
        }
        self.cascaded = true;
        if self.ctx.kind != SessionKind::Game || !self.ctx.cascade_once.claim() {
            return;
        }
        cascade_linked_children(&self.ctx.registry, self.ctx.session_id);
    }

    async fn run_hooks(&mut self) {
        if self.hooks_ran {
            return;
        }
        self.hooks_ran = true;
        let hooks = self.ctx.post_exit_hooks.clone();
        let hook_context = self.ctx.hook_context.clone();
        let joined = run_blocking(move || {
            log_hook_warnings(&hooks, &hook_context);
            Ok(())
        })
        .await;
        if let Err(error) = joined {
            tracing::warn!(%error, "post-exit launch hooks failed");
        }
    }

    /// The appear window to hand the deregister step (and the cascade) to the
    /// Steam game watch with, or `None` when this guard finishes the session
    /// itself: [`APPEAR_TIMEOUT`] when the helper exited successfully (code 0,
    /// no signal), and the short [`SIGNALLED_APPEAR_TIMEOUT`] when a signal
    /// killed it, because a signal after its `steam -applaunch` line leaves
    /// the game starting. A helper with a non-zero exit code, or one that
    /// could not be waited on, never started the game. Sessions without a
    /// watch never hand off.
    fn steam_appear_window(&self, code: Option<i32>, signal: Option<i32>) -> Option<Duration> {
        self.ctx.deregister_handoff.as_ref()?;
        match (code, signal) {
            (_, Some(_)) => Some(SIGNALLED_APPEAR_TIMEOUT),
            (Some(0), None) => Some(APPEAR_TIMEOUT),
            _ => None,
        }
    }

    /// Removes the session with its exit status, or passes the step to the
    /// Steam game watch with `appear_window` (see
    /// [`Self::steam_appear_window`]). Without a window the handoff sender is
    /// dropped, which ends the watch. A refused handoff (the watch already
    /// finished) falls back to cascading and deregistering here, so a linked
    /// trainer is never orphaned.
    fn deregister(
        &mut self,
        appear_window: Option<Duration>,
        code: Option<i32>,
        signal: Option<i32>,
    ) {
        if self.deregistered {
            return;
        }
        self.deregistered = true;
        let handoff = self.ctx.deregister_handoff.take();
        if let (Some(handoff), Some(appear_window)) = (handoff, appear_window) {
            if handoff.send(appear_window).is_ok() {
                // The watch cascades when the game itself ends.
                self.cascaded = true;
                return;
            }
        }
        self.cascade();
        self.ctx
            .registry
            .deregister_with_exit(self.ctx.session_id, code, signal);
    }

    async fn unregister_portal(&mut self) {
        if self.portal_unregistered {
            return;
        }
        self.portal_unregistered = true;
        let Some(portal) = self.ctx.portal_guard.take() else {
            return;
        };
        if let Err(error) = portal.unregister().await {
            tracing::warn!(%error, "gamemode portal unregister failed");
        }
    }
}

impl Drop for SessionGuard {
    fn drop(&mut self) {
        self.publish_exited(None, None);
        self.cascade_from_drop();
        self.hooks_from_drop();
        self.deregister_from_drop();
        self.portal_from_drop();
    }
}

impl SessionGuard {
    fn cascade_from_drop(&mut self) {
        if self.cascaded {
            return;
        }
        self.cascaded = true;
        if self.ctx.kind != SessionKind::Game || !self.ctx.cascade_once.claim() {
            return;
        }
        // Registry locks panic on poison; a panic while already unwinding
        // would abort, so the call is caught.
        catch_registry(|| cascade_linked_children(&self.ctx.registry, self.ctx.session_id));
    }

    fn hooks_from_drop(&mut self) {
        if self.hooks_ran {
            return;
        }
        self.hooks_ran = true;
        let hooks = self.ctx.post_exit_hooks.clone();
        let hook_context = self.ctx.hook_context.clone();
        let Ok(handle) = Handle::try_current() else {
            return;
        };
        handle.spawn_blocking(move || log_hook_warnings(&hooks, &hook_context));
    }

    fn deregister_from_drop(&mut self) {
        if self.deregistered {
            return;
        }
        self.deregistered = true;
        let registry = Arc::clone(&self.ctx.registry);
        let session_id = self.ctx.session_id;
        catch_registry(move || registry.deregister(session_id));
    }

    fn portal_from_drop(&mut self) {
        if self.portal_unregistered {
            return;
        }
        self.portal_unregistered = true;
        let Some(portal) = self.ctx.portal_guard.take() else {
            return;
        };
        let Ok(handle) = Handle::try_current() else {
            return;
        };
        handle.spawn(async move {
            if let Err(error) = portal.unregister().await {
                tracing::warn!(%error, "gamemode portal unregister failed");
            }
        });
    }
}

fn log_hook_warnings(hooks: &[LaunchHook], context: &LaunchHookExecutionContext) {
    for warning in run_post_exit_hooks(hooks, context) {
        tracing::warn!(
            hook_id = warning.hook_id.as_deref().unwrap_or(""),
            code = warning.code.as_deref().unwrap_or(""),
            message = %warning.message,
            "post-exit launch hook warning"
        );
    }
}

/// Signals a game session's linked trainers with `LinkedSessionExit`. Shared
/// by the normal finish path, the drop path and the Steam game watch, so
/// every game ending cascades through one implementation.
pub(super) fn cascade_linked_children(
    registry: &Arc<LaunchSessionRegistry>,
    session_id: SessionId,
) {
    let signalled = registry.cancel_linked_children(session_id, TeardownReason::LinkedSessionExit);
    if signalled > 0 {
        tracing::info!(
            game_session_id = %session_id,
            linked_trainers = signalled,
            "launch session: cascading LinkedSessionExit to trainer children"
        );
    }
}

/// Claims a game session's one linked-trainer cascade. The finalizer and
/// the `proton_run` game watch share a clone: whichever ends the game first
/// cascades, the other skips, so a trainer gets `LinkedSessionExit` once.
#[derive(Debug, Clone, Default)]
pub(super) struct CascadeOnce(Arc<AtomicBool>);

impl CascadeOnce {
    /// `true` exactly once, for the first caller.
    pub(super) fn claim(&self) -> bool {
        !self.0.swap(true, Ordering::AcqRel)
    }
}

/// Registry locks panic on poison. Teardown must not turn that into an abort
/// while the session task is already unwinding.
pub(super) fn catch_registry(work: impl FnOnce()) {
    let _ = std::panic::catch_unwind(AssertUnwindSafe(work));
}
