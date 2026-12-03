//! Steam game exit watch while the helper still runs (YAN-2838).
//!
//! A game that appeared and exited before `steam-launch-helper.sh` handed
//! off must end within the normal miss window after the handoff, while a
//! game that was never seen before the handoff keeps the full appear window.
//! Same scripted probe and paused Tokio time as `steam_watch`.

use crosshook_core::launch::TeardownReason;

use super::super::steam_watch::{APPEAR_TIMEOUT, EXIT_MISS_THRESHOLD, POLL_INTERVAL};
use super::steam_watch::{advance, settle, start_watch, ScriptedProbe};

/// How long the helper runs before it hands off in these tests (about the
/// real helper's 30 s).
const HELPER_PROBES: u32 = 15;

/// Advances `polls` poll intervals one at a time, so every poll timer fires
/// (one large `advance` would fire a re-armed sleep only once).
async fn advance_polls(polls: u32) {
    for _ in 0..polls {
        advance(POLL_INTERVAL).await;
    }
}

/// The issue's case: the game is up within seconds, is closed (or crashes)
/// before the helper exits, and is gone at the handoff. The session ends
/// [`EXIT_MISS_THRESHOLD`] polls after the handoff, not at [`APPEAR_TIMEOUT`].
#[tokio::test(start_paused = true)]
async fn a_game_that_exited_before_the_handoff_ends_within_the_miss_window() {
    // Seen by the first probe, gone from then on.
    let probe = ScriptedProbe::new(&[true, false]);
    let mut running = start_watch(&probe);
    settle().await;
    assert_eq!(probe.calls(), 0, "no probe before the first poll interval");

    advance(POLL_INTERVAL).await;
    assert_eq!(probe.calls(), 1, "the watch probes while the helper runs");
    advance_polls(HELPER_PROBES - 1).await;
    assert_eq!(probe.calls(), 1, "a game already seen is not probed again");
    assert!(running.registered(), "the helper still owns the session");

    running.hand_off();
    settle().await;
    for _ in 1..EXIT_MISS_THRESHOLD {
        advance(POLL_INTERVAL).await;
        assert!(running.registered(), "fewer misses than the threshold");
    }
    advance(POLL_INTERVAL).await;
    assert!(
        !running.registered(),
        "ended {EXIT_MISS_THRESHOLD} polls after the handoff"
    );
    assert_eq!(probe.calls(), 1 + EXIT_MISS_THRESHOLD as usize);
    running.task.await.unwrap();
    assert!(!running.outcome.was_killed(), "the watch never kills");
}

/// A game seen before the handoff and still running after it keeps its
/// session while it is visible, and ends after the usual consecutive misses.
#[tokio::test(start_paused = true)]
async fn a_game_seen_before_the_handoff_keeps_its_session_while_visible() {
    // Seen before the handoff, two hits after it, then gone.
    let probe = ScriptedProbe::new(&[true, true, true, false]);
    let mut running = start_watch(&probe);
    settle().await;
    advance_polls(HELPER_PROBES).await;
    assert_eq!(probe.calls(), 1);

    running.hand_off();
    settle().await;
    for _ in 0..(2 + EXIT_MISS_THRESHOLD - 1) {
        advance(POLL_INTERVAL).await;
        assert!(running.registered());
    }
    advance(POLL_INTERVAL).await;
    assert!(!running.registered(), "the third consecutive miss ends it");
    running.task.await.unwrap();
}

/// A slow start (shader pre-cache, an update, a first-run installer) is
/// never seen before the handoff, so the full appear window still applies.
#[tokio::test(start_paused = true)]
async fn a_game_not_seen_before_the_handoff_keeps_the_full_appear_window() {
    let probe = ScriptedProbe::new(&[false]);
    let mut running = start_watch(&probe);
    settle().await;
    advance_polls(HELPER_PROBES).await;
    assert_eq!(
        probe.calls(),
        HELPER_PROBES as usize,
        "one probe per poll interval until the game is seen"
    );

    running.hand_off();
    settle().await;
    advance(APPEAR_TIMEOUT - POLL_INTERVAL).await;
    assert!(running.registered(), "still inside the appear window");
    advance(POLL_INTERVAL).await;
    assert!(!running.registered(), "deregistered at the appear timeout");
    running.task.await.unwrap();
}

/// A slow-starting game that appears minutes after the handoff keeps
/// running as long as it stays visible.
#[tokio::test(start_paused = true)]
async fn a_slow_game_that_appears_after_the_handoff_is_not_ended() {
    // Not visible for the helper's probes, the handoff probe and five
    // minutes after it, then visible for good.
    let unseen = HELPER_PROBES as usize + 1 + 150;
    let mut script = vec![false; unseen];
    script.push(true);
    let probe = ScriptedProbe::new(&script);
    let mut running = start_watch(&probe);
    settle().await;
    advance_polls(HELPER_PROBES).await;
    running.hand_off();
    settle().await;

    advance_polls(2 * APPEAR_TIMEOUT.as_secs() as u32 / POLL_INTERVAL.as_secs() as u32).await;
    assert!(running.registered(), "a visible game keeps its session");

    assert!(running
        .registry
        .cancel_session(running.id, TeardownReason::UserRequest));
    settle().await;
    assert!(!running.registered());
    running.task.await.unwrap();
}

/// Probes that cannot tell (failed host `ps`) before the handoff do not
/// count as a sighting: the full appear window still applies.
#[tokio::test(start_paused = true)]
async fn unknown_probes_before_the_handoff_are_not_a_sighting() {
    let mut script = vec![None; HELPER_PROBES as usize];
    script.push(Some(false));
    let probe = ScriptedProbe::with_unknowns(&script);
    let mut running = start_watch(&probe);
    settle().await;
    advance_polls(HELPER_PROBES).await;
    assert_eq!(probe.calls(), HELPER_PROBES as usize);

    running.hand_off();
    settle().await;
    advance(APPEAR_TIMEOUT - POLL_INTERVAL).await;
    assert!(running.registered(), "still inside the appear window");
    advance(POLL_INTERVAL).await;
    assert!(!running.registered());
    running.task.await.unwrap();
}

/// A reset while the helper runs stops the pre-handoff probing; the session
/// still ends at the handoff without another probe.
#[tokio::test(start_paused = true)]
async fn a_reset_before_the_handoff_stops_probing() {
    let probe = ScriptedProbe::new(&[false]);
    let mut running = start_watch(&probe);
    settle().await;
    advance_polls(2).await;
    assert_eq!(probe.calls(), 2);

    assert!(running
        .registry
        .cancel_session(running.id, TeardownReason::UserRequest));
    settle().await;
    advance_polls(10).await;
    assert_eq!(probe.calls(), 2, "no probe after the reset");
    assert!(running.registered(), "the helper still owns the session");

    running.hand_off();
    settle().await;
    assert!(!running.registered());
    assert_eq!(probe.calls(), 2);
    assert_eq!(running.outcome.reason(), Some(TeardownReason::UserRequest));
    running.task.await.unwrap();
}
