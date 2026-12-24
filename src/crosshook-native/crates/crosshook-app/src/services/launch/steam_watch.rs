//! Steam game exit watch.
//!
//! A `steam_applaunch` game session's child is `steam-launch-helper.sh`,
//! which starts the game through Steam and exits about 30 s later while the
//! game keeps running. For those sessions this watcher replaces the plain
//! cancel drain and owns deregistration:
//!
//! - Until the helper exits it records any cancel reason, like the drain.
//!   A reset during the helper's startup only records the reason: the
//!   session ends when the helper exits (at the handoff, or through the
//!   finalizer when the helper failed).
//! - While the helper runs (and nothing was cancelled) it also probes every
//!   [`POLL_INTERVAL`] until the game is first seen, then stops. A game seen
//!   before the handoff skips the appear window: the watch goes straight to
//!   the miss count, so a game that was closed or crashed while the helper
//!   still ran ends about `EXIT_MISS_THRESHOLD * POLL_INTERVAL` after the
//!   handoff instead of lingering for the whole appear window. A game not
//!   seen yet (slow start, unknown probes) keeps the full window.
//! - When the helper exits successfully (code 0, no signal), the finalizer
//!   hands its deregister step off (a oneshot carrying a [`SteamHandoff`])
//!   instead of deregistering. The watcher waits up to that window
//!   ([`APPEAR_TIMEOUT`]) for the game executable to be visible, then polls
//!   every [`POLL_INTERVAL`] until it has been missing for
//!   [`EXIT_MISS_THRESHOLD`] consecutive probes, and deregisters with no exit
//!   status. A game that never appears is deregistered at the timeout. A
//!   probe that cannot tell (the host `ps` query failed) neither counts as a
//!   miss nor resets the count.
//! - A helper killed by a signal may have been signalled before or after its
//!   `steam -applaunch` line, so it hands off too, but with the short
//!   [`SIGNALLED_APPEAR_TIMEOUT`] window.
//! - A helper that exited with a non-zero code, or could not be waited on
//!   (no status), never started the game: the finalizer deregisters with the
//!   real status and drops the handoff sender, which ends the watcher
//!   without probing.
//! - After the handoff, a cancel (the user reset) or a closed cancel channel
//!   deregisters at once.
//! - Once the watch owns the session, it also owns the linked-trainer
//!   cascade: every ending after a handoff sends `LinkedSessionExit` to the
//!   game's trainers right after deregistering, as a `proton_run` game's
//!   finalizer does. The helper's own exit is not the game's exit, so the
//!   finalizer leaves the cascade to the watch when it hands off.
//! - The profile's post-exit hooks come with the handoff for the same reason.
//!   Every ending runs them once, after deregistering and cascading, so a
//!   slow hook does not keep a closed game listed as running. A relaunch in
//!   that short time can overlap them. A reset ends the session, so the hooks
//!   run then even if the game is still open.
//!
//! The watcher never signals or kills anything: it only probes by executable
//! name (same name-based match as the old UI poll, so a same-named process
//! keeps the session alive). If the finalizer never hands off (the session
//! task was dropped or panicked), its `Drop` deregisters as before and the
//! watcher exits when the handoff sender is dropped.

use std::sync::Arc;
use std::time::Duration;

use crosshook_core::launch::{
    LaunchRequest, LaunchSessionRegistry, SessionId, SessionKind, TeardownReason, WatchdogOutcome,
    METHOD_STEAM_APPLAUNCH,
};
use tokio::sync::{broadcast, oneshot};
use tokio::time::Instant;

use super::finalizer::cascade_linked_children;
use super::post_exit::PostExitHooks;
use super::run_blocking;
use crate::services::BoxFuture;

/// How long the game may take to become visible after the helper exited.
///
/// Deliberately generous: Steam can run shader pre-caching, a game update or
/// a first-run installer between the helper's exit and the game process
/// appearing, and ending the session then would show a running game as
/// stopped. The cost of a long value is only how long a game that never
/// appears (Steam refused or the user closed a dialog) lingers as running;
/// a reset still ends it immediately.
pub(super) const APPEAR_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// Appear window after the helper was killed by a signal.
///
/// The helper starts the game in the background and does not forward
/// signals, so a signal after its `steam -applaunch` line leaves the game
/// starting while a signal before it starts nothing, and the exit status
/// cannot tell the two apart. A game Steam was told to start is normally
/// visible within this window; a session whose launch never happened
/// lingers only this long instead of [`APPEAR_TIMEOUT`].
pub(super) const SIGNALLED_APPEAR_TIMEOUT: Duration = Duration::from_secs(60);

/// Probe cadence, matching the gamescope watchdog's poll interval.
pub(super) const POLL_INTERVAL: Duration = Duration::from_secs(2);

/// Consecutive negative probes that end a visible game's session; any
/// positive probe resets the count, and an unknown probe does neither.
///
/// One miss is not proof the game exited: some games briefly re-exec
/// themselves. The registry session cannot come back after a false
/// negative, so the watch waits about `3 * POLL_INTERVAL` (6 s) of absence
/// before ending it.
pub(super) const EXIT_MISS_THRESHOLD: u32 = 3;

/// Whether a process with the given executable name is running: `Some` when
/// known, `None` when the probe could not tell. Production runs
/// [`crosshook_core::launch::probe_process_running`] on the blocking pool
/// (it may shell out to host `ps` under Flatpak); tests return ready
/// futures so paused Tokio time stays deterministic.
pub(super) type ProcessProbe =
    Arc<dyn Fn(String) -> BoxFuture<'static, Option<bool>> + Send + Sync>;

/// The production probe. A failed host `ps` query or a failed blocking task
/// is unknown, not "not visible".
pub(super) fn default_probe() -> ProcessProbe {
    Arc::new(|exe: String| {
        Box::pin(async move {
            match run_blocking(move || Ok(crosshook_core::launch::probe_process_running(&exe)))
                .await
            {
                Ok(visible) => visible,
                Err(error) => {
                    tracing::warn!(%error, "steam game probe failed");
                    None
                }
            }
        })
    })
}

/// Executable name to watch when the session is a Steam game launch, or
/// `None` when the plain cancel consumer applies (other methods, trainers,
/// trainer-only requests, or no usable executable name).
pub(super) fn steam_game_exe(
    request: &LaunchRequest,
    kind: SessionKind,
    execution_method: &str,
) -> Option<String> {
    if kind != SessionKind::Game
        || execution_method != METHOD_STEAM_APPLAUNCH
        || request.launch_trainer_only
    {
        return None;
    }
    let exe = request.game_executable_name();
    (!exe.is_empty()).then_some(exe)
}

/// Everything one watch needs.
pub(super) struct SteamWatch {
    pub session_id: SessionId,
    pub exe_name: String,
    pub registry: Arc<LaunchSessionRegistry>,
    pub outcome: WatchdogOutcome,
    pub probe: ProcessProbe,
}

/// What the finalizer hands over when the helper exits before the game.
#[derive(Debug)]
pub(super) struct SteamHandoff {
    /// How long the game may take to become visible.
    pub appear_timeout: Duration,
    /// Hooks to run once the session ended; `None` when they already ran.
    pub post_exit_hooks: Option<PostExitHooks>,
}

/// What the helper phase ended with: the finalizer's handoff, whether a
/// reset arrived while the helper ran, and whether the game was seen.
struct HelperExit {
    handoff: SteamHandoff,
    cancelled: bool,
    seen: bool,
}

/// Runs the watch to completion. Spawned as the session's cancel consumer;
/// `handoff` resolves when the finalizer passes the session's end over.
pub(super) async fn watch_steam_game(
    watch: SteamWatch,
    mut cancel_rx: broadcast::Receiver<TeardownReason>,
    handoff: oneshot::Receiver<SteamHandoff>,
) {
    let Some(HelperExit {
        handoff,
        cancelled,
        seen,
    }) = wait_for_handoff(&watch, &mut cancel_rx, handoff).await
    else {
        return;
    };

    // Phase 2: the helper exited and the watcher owns the cascade, the hooks
    // and deregistration.
    if !cancelled {
        tokio::select! {
            () = wait_for_game_exit(&watch, handoff.appear_timeout, seen) => {}
            received = cancel_rx.recv() => {
                if let Ok(reason) = received {
                    watch.outcome.record_reason(reason);
                }
            }
        }
    }
    // Deregister first: a trainer starting now finds no game to link to,
    // while every trainer already linked is still reached by its parent id.
    let removed = watch
        .registry
        .deregister_with_exit(watch.session_id, None, None);
    cascade_linked_children(&watch.registry, watch.session_id);
    tracing::info!(
        session_id = %watch.session_id,
        removed,
        cancelled,
        "steam game watch finished"
    );
    if let Some(hooks) = handoff.post_exit_hooks {
        hooks.run().await;
    }
}

/// Phase 1: the helper is still running. Records any cancel reason and,
/// until the game is first seen or a reset arrives, probes every
/// [`POLL_INTERVAL`]. `None` when the finalizer deregistered itself (dropped
/// handoff sender) or the session entry is already gone (closed channel).
async fn wait_for_handoff(
    watch: &SteamWatch,
    cancel_rx: &mut broadcast::Receiver<TeardownReason>,
    mut handoff: oneshot::Receiver<SteamHandoff>,
) -> Option<HelperExit> {
    let mut cancelled = false;
    // Whether a known-positive probe saw the game before the handoff.
    let mut seen = false;
    loop {
        tokio::select! {
            visible = probe_after(watch, POLL_INTERVAL), if !seen && !cancelled => {
                if visible == Some(true) {
                    tracing::debug!(
                        session_id = %watch.session_id,
                        "steam game visible before the helper handed off"
                    );
                    seen = true;
                }
            }
            handed = &mut handoff => {
                // `Err`: the finalizer deregistered itself (drop path).
                let handoff = handed.ok()?;
                return Some(HelperExit { handoff, cancelled, seen });
            }
            received = cancel_rx.recv(), if !cancelled => match received {
                Ok(reason) => {
                    watch.outcome.record_reason(reason);
                    cancelled = true;
                }
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    if let Some(reason) = latest_reason(cancel_rx) {
                        watch.outcome.record_reason(reason);
                    }
                    cancelled = true;
                }
                // The entry is gone already; the finalizer's handoff will
                // fail and it deregisters (a no-op) itself.
                Err(broadcast::error::RecvError::Closed) => return None,
            },
        }
    }
}

/// Waits up to `appear_timeout` for the game to appear, then for it to stay
/// gone for [`EXIT_MISS_THRESHOLD`] consecutive known misses. Unknown probes
/// before the game appeared only let the appear window run on. A game
/// `seen_before_handoff` already appeared, so the miss count starts at once.
async fn wait_for_game_exit(
    watch: &SteamWatch,
    appear_timeout: Duration,
    seen_before_handoff: bool,
) {
    let deadline = Instant::now() + appear_timeout;
    while !seen_before_handoff && probe(watch).await != Some(true) {
        if Instant::now() >= deadline {
            tracing::info!(
                session_id = %watch.session_id,
                "steam game never became visible; ending the session"
            );
            return;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    wait_until_gone(watch.session_id, &watch.exe_name, &watch.probe).await;
}

/// Polls `exe_name` every [`POLL_INTERVAL`] until it has been missing for
/// [`EXIT_MISS_THRESHOLD`] consecutive known probes. A positive probe resets
/// the count and an unknown one does neither. Shared by the Steam and the
/// `proton_run` game watches, so both decide "the game is gone" alike.
pub(super) async fn wait_until_gone(session_id: SessionId, exe_name: &str, probe: &ProcessProbe) {
    let mut misses = 0;
    loop {
        tokio::time::sleep(POLL_INTERVAL).await;
        match probe(exe_name.to_owned()).await {
            Some(true) => misses = 0,
            Some(false) => {
                misses += 1;
                if misses >= EXIT_MISS_THRESHOLD {
                    return;
                }
            }
            None => tracing::debug!(
                %session_id,
                misses,
                "game probe could not tell; keeping the miss count"
            ),
        }
    }
}

async fn probe(watch: &SteamWatch) -> Option<bool> {
    (watch.probe)(watch.exe_name.clone()).await
}

/// One probe after `delay`. Dropped unfinished when another branch of the
/// helper-phase `select!` wins; the next loop iteration re-arms it.
async fn probe_after(watch: &SteamWatch, delay: Duration) -> Option<bool> {
    tokio::time::sleep(delay).await;
    probe(watch).await
}

/// The most recent reason still buffered after a lag.
fn latest_reason(cancel_rx: &mut broadcast::Receiver<TeardownReason>) -> Option<TeardownReason> {
    let mut latest = None;
    while let Ok(reason) = cancel_rx.try_recv() {
        latest = Some(reason);
    }
    latest
}
