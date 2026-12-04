//! `proton_run` game exit watch (YAN-3096).
//!
//! A `proton_run` game runs as `proton waitforexitandrun <game.exe>`, and
//! that process is the session's child. Proton's `steam.exe` wrapper stays
//! alive while any other non-system process runs in the prefix, a trainer
//! included, so the child can outlive the game by as long as the trainer
//! runs. Waiting for the child alone would keep the game session open and
//! hold back the `LinkedSessionExit` cascade the trainer should get when the
//! game ends.
//!
//! This watch runs beside the child of a `proton_run` game session whose
//! cancel consumer is the plain drain, with the Steam game watch's probe and
//! miss rule. A gamescope game session gets none: its child is gamescope,
//! which the gamescope watchdog already tears down when the game exits, and
//! that watchdog treats the closed cancel channel of a deregistered session
//! as a cancel.
//!
//!
//! - It probes the game executable every [`POLL_INTERVAL`] until it is first
//!   seen. A game not seen within [`APPEAR_TIMEOUT`] (a launcher that starts
//!   a differently named game, probes that cannot tell) stops the watch: the
//!   child's exit ends the session as before.
//! - Once seen, a game missing for [`EXIT_MISS_THRESHOLD`] consecutive known
//!   probes has exited: the watch deregisters the session with no exit
//!   status and cascades `LinkedSessionExit` to its trainers.
//! - When the child exits first, the finalizer drops the stop sender and the
//!   watch stands down; the finalizer ends the session as before.
//!
//! The finalizer and the watch share one [`CascadeOnce`], so a trainer gets
//! the cascade once, whichever ends the game first, and the registry ignores
//! the second deregister. The session's event stream is untouched: its
//! `Exited` still comes from the child's exit. The watch never signals or
//! kills anything, neither the lingering wrapper nor the trainer; the
//! cascade alone drives trainer teardown. It matches by executable name, as
//! the Steam watch does: a same-named process keeps the session open, and a
//! launcher whose own executable exits while a differently named game keeps
//! running ends the session early (an accepted limitation of the name probe).

use std::sync::Arc;

use crosshook_core::launch::{
    LaunchRequest, LaunchSessionRegistry, SessionId, SessionKind, METHOD_PROTON_RUN,
};
use tokio::sync::oneshot::{self, error::TryRecvError};
use tokio::time::Instant;

use super::finalizer::{cascade_linked_children, CascadeOnce};
use super::gamescope::CancelConsumer;
use super::steam_watch::{wait_until_gone, ProcessProbe, APPEAR_TIMEOUT, POLL_INTERVAL};

#[cfg(doc)]
use super::steam_watch::EXIT_MISS_THRESHOLD;

/// Executable name to watch when the session is a `proton_run` game launch
/// drained by `consumer`, or `None` (a gamescope watchdog consumer, other
/// methods, trainers, trainer-only requests, or no usable executable name).
pub(super) fn proton_game_exe(
    request: &LaunchRequest,
    kind: SessionKind,
    execution_method: &str,
    consumer: &CancelConsumer,
) -> Option<String> {
    if kind != SessionKind::Game
        || execution_method != METHOD_PROTON_RUN
        || request.launch_trainer_only
        || *consumer != CancelConsumer::Drain
    {
        return None;
    }
    let exe = request.game_executable_name();
    (!exe.is_empty()).then_some(exe)
}

/// Everything one watch needs.
pub(super) struct ProtonWatch {
    pub session_id: SessionId,
    pub exe_name: String,
    pub registry: Arc<LaunchSessionRegistry>,
    pub probe: ProcessProbe,
    /// Shared with the session's finalizer.
    pub cascade: CascadeOnce,
}

/// Runs the watch until the game exits or `stop` resolves (its sender is
/// dropped when the child exited and the finalizer took over).
pub(super) async fn watch_proton_game(watch: ProtonWatch, mut stop: oneshot::Receiver<()>) {
    tokio::select! {
        biased;
        _ = &mut stop => return,
        exited = wait_for_game_exit(&watch) => if !exited {
            return;
        },
    }
    // The child may have exited during the last probe: then the finalizer
    // deregisters with the real exit status instead.
    if !matches!(stop.try_recv(), Err(TryRecvError::Empty)) {
        return;
    }
    // Deregister first, as the Steam watch does: a trainer starting now
    // finds no game to link to, while every linked trainer is still reached
    // by its parent id.
    let removed = watch
        .registry
        .deregister_with_exit(watch.session_id, None, None);
    let cascaded = watch.cascade.claim();
    if cascaded {
        cascade_linked_children(&watch.registry, watch.session_id);
    }
    tracing::info!(
        session_id = %watch.session_id,
        removed,
        cascaded,
        "proton_run game exited while its Proton process still runs; session ended"
    );
}

/// `true` once the game was seen and then stayed gone; `false` when it was
/// not seen within [`APPEAR_TIMEOUT`].
async fn wait_for_game_exit(watch: &ProtonWatch) -> bool {
    let deadline = Instant::now() + APPEAR_TIMEOUT;
    loop {
        tokio::time::sleep(POLL_INTERVAL).await;
        if (watch.probe)(watch.exe_name.clone()).await == Some(true) {
            break;
        }
        if Instant::now() >= deadline {
            tracing::info!(
                session_id = %watch.session_id,
                "proton_run game never became visible; leaving the session to its child"
            );
            return false;
        }
    }
    wait_until_gone(watch.session_id, &watch.exe_name, &watch.probe).await;
    true
}
