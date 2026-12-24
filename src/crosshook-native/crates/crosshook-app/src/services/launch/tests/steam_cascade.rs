//! Linked-trainer cascade of a Steam game session (YAN-2834): the Steam
//! game watch, not the helper's exit, ends the game's trainers.

use std::sync::Arc;

use crosshook_core::launch::{SessionKind, TeardownReason};
use tokio::sync::broadcast;

use super::super::steam_watch::{
    APPEAR_TIMEOUT, EXIT_MISS_THRESHOLD, POLL_INTERVAL, SIGNALLED_APPEAR_TIMEOUT,
};
use super::helpers::{exit_code, Harness, Metadata};
use super::steam_watch::{
    advance, handed_off, settle, start_watch, steam_guard, Running, ScriptedProbe,
};

/// Registers a trainer on `running`'s profile, linked to the game session.
fn link_trainer(running: &Running) -> broadcast::Receiver<TeardownReason> {
    let (_trainer, trainer_rx, parent) = running.registry.register_and_link_to_parent_of_kind(
        SessionKind::Trainer,
        "steam-profile",
        SessionKind::Game,
    );
    assert_eq!(
        parent,
        Some(running.id),
        "the trainer is linked to the game"
    );
    trainer_rx
}

/// YAN-2834: when the watch sees the Steam game exit it ends the linked
/// trainer too, exactly like a `proton_run` game's finalizer.
#[tokio::test(start_paused = true)]
async fn the_game_exit_cascades_linked_session_exit_to_the_trainer() {
    let probe = ScriptedProbe::new(&[true, false]);
    let mut running = start_watch(&probe);
    running.hand_off();
    settle().await;
    let mut trainer_rx = link_trainer(&running);
    assert_eq!(
        trainer_rx.try_recv(),
        Err(broadcast::error::TryRecvError::Empty),
        "nothing is sent while the game runs"
    );

    for _ in 0..EXIT_MISS_THRESHOLD {
        advance(POLL_INTERVAL).await;
    }
    assert!(!running.registered());
    assert_eq!(trainer_rx.try_recv(), Ok(TeardownReason::LinkedSessionExit));
    running.task.await.unwrap();
}

/// Every way the watch ends the game session also ends its linked trainer:
/// a reset while the game runs and a game that never appeared.
#[tokio::test(start_paused = true)]
async fn every_watch_ending_cascades_to_the_trainer() {
    // A reset while the game runs.
    let probe = ScriptedProbe::new(&[true]);
    let mut running = start_watch(&probe);
    running.hand_off();
    settle().await;
    let mut trainer_rx = link_trainer(&running);
    assert!(running
        .registry
        .cancel_session(running.id, TeardownReason::UserRequest));
    settle().await;
    assert!(!running.registered());
    assert_eq!(trainer_rx.try_recv(), Ok(TeardownReason::LinkedSessionExit));
    running.task.await.unwrap();

    // A game that never appeared.
    let probe = ScriptedProbe::new(&[false]);
    let mut running = start_watch(&probe);
    let mut trainer_rx = link_trainer(&running);
    running.hand_off_with(SIGNALLED_APPEAR_TIMEOUT);
    for _ in 0..=SIGNALLED_APPEAR_TIMEOUT.as_secs() / POLL_INTERVAL.as_secs() {
        advance(POLL_INTERVAL).await;
    }
    assert!(!running.registered());
    assert_eq!(trainer_rx.try_recv(), Ok(TeardownReason::LinkedSessionExit));
    running.task.await.unwrap();
}

/// The helper exiting is not the game exiting: a trainer linked while the
/// helper ran must keep running after a successful handoff, and the watch
/// cascades only when the game itself is gone.
#[tokio::test]
async fn a_handed_off_helper_exit_does_not_cascade_to_the_trainer() {
    let harness = Harness::new(Metadata::Disabled);
    let (guard, id, mut handoff_rx) = steam_guard(&harness);
    let registry = Arc::clone(harness.service.registry());
    let (_trainer, mut trainer_rx, parent) = registry.register_and_link_to_parent_of_kind(
        SessionKind::Trainer,
        "finalizer-profile",
        SessionKind::Game,
    );
    assert_eq!(parent, Some(id));

    guard.finish(Some(exit_code(0))).await;
    assert_eq!(handed_off(&mut handoff_rx), Ok(APPEAR_TIMEOUT));
    assert_eq!(
        trainer_rx.try_recv(),
        Err(broadcast::error::TryRecvError::Empty),
        "the game still runs; the watch owns the cascade"
    );
}

/// A refused handoff (the watch is gone) still cascades, so the trainer is
/// never orphaned.
#[tokio::test]
async fn a_refused_handoff_still_cascades_to_the_trainer() {
    let harness = Harness::new(Metadata::Disabled);
    let (guard, id, handoff_rx) = steam_guard(&harness);
    let registry = Arc::clone(harness.service.registry());
    let (_trainer, mut trainer_rx, parent) = registry.register_and_link_to_parent_of_kind(
        SessionKind::Trainer,
        "finalizer-profile",
        SessionKind::Game,
    );
    assert_eq!(parent, Some(id));
    drop(handoff_rx);

    guard.finish(Some(exit_code(0))).await;
    assert_eq!(trainer_rx.try_recv(), Ok(TeardownReason::LinkedSessionExit));
}

/// End to end: the guard hands off at the helper's exit without touching the
/// trainer, and the watch it handed off to sends exactly one
/// `LinkedSessionExit` when the game is gone.
#[tokio::test(start_paused = true)]
async fn the_guard_and_the_watch_cascade_exactly_once_at_game_exit() {
    use crosshook_core::launch::{LaunchSessionRegistry, WatchdogOutcome};
    use tokio::sync::oneshot;

    use super::super::finalizer::SessionGuard;
    use super::super::steam_watch::{watch_steam_game, SteamWatch};
    use super::super::types::{EventPublisher, SessionContext};
    use super::helpers::{session_context, LaunchCase};

    let harness = Harness::new(Metadata::Disabled);
    let registry = Arc::new(LaunchSessionRegistry::new());
    let (id, cancel_rx) = registry.register(SessionKind::Game, "steam-profile");
    let (_trainer, mut trainer_rx, parent) = registry.register_and_link_to_parent_of_kind(
        SessionKind::Trainer,
        "steam-profile",
        SessionKind::Game,
    );
    assert_eq!(parent, Some(id));
    let probe = ScriptedProbe::new(&[true, false]);
    let (handoff, handoff_rx) = oneshot::channel();
    let watch = SteamWatch {
        session_id: id,
        exe_name: "Game.exe".to_string(),
        registry: Arc::clone(&registry),
        outcome: WatchdogOutcome::new(),
        probe: probe.probe(),
    };
    let task = tokio::spawn(watch_steam_game(watch, cancel_rx, handoff_rx));
    let ctx = SessionContext {
        operation_id: None,
        steam_handoff: Some(handoff),
        ..session_context(
            &harness,
            Arc::clone(&registry),
            id,
            &LaunchCase::new(SessionKind::Game, "steam_applaunch", String::new()),
        )
    };
    let (publisher, _events) = EventPublisher::channel(id);

    SessionGuard::new(ctx, publisher)
        .finish(Some(exit_code(0)))
        .await;
    settle().await;
    assert_eq!(
        trainer_rx.try_recv(),
        Err(broadcast::error::TryRecvError::Empty),
        "the helper exited; the game still runs"
    );

    for _ in 0..EXIT_MISS_THRESHOLD {
        advance(POLL_INTERVAL).await;
    }
    task.await.unwrap();
    assert_eq!(trainer_rx.try_recv(), Ok(TeardownReason::LinkedSessionExit));
    assert_eq!(
        trainer_rx.try_recv(),
        Err(broadcast::error::TryRecvError::Empty),
        "exactly one cascade"
    );
}

/// A signalled helper hands off too, so it must not end the trainer either.
#[tokio::test]
async fn a_signalled_helper_does_not_cascade_to_the_trainer() {
    use std::os::unix::process::ExitStatusExt;

    let harness = Harness::new(Metadata::Disabled);
    let (guard, id, mut handoff_rx) = steam_guard(&harness);
    let registry = Arc::clone(harness.service.registry());
    let (_trainer, mut trainer_rx, parent) = registry.register_and_link_to_parent_of_kind(
        SessionKind::Trainer,
        "finalizer-profile",
        SessionKind::Game,
    );
    assert_eq!(parent, Some(id));

    guard
        .finish(Some(std::process::ExitStatus::from_raw(15)))
        .await;
    assert_eq!(handed_off(&mut handoff_rx), Ok(SIGNALLED_APPEAR_TIMEOUT));
    assert_eq!(
        trainer_rx.try_recv(),
        Err(broadcast::error::TryRecvError::Empty)
    );
}
