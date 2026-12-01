//! Ports of every Vitest `useLaunchState` case (`useLaunchState.test.ts`,
//! `useLaunchState.events.test.ts`), plus every transition of the machine,
//! driven by scripted service results and session events.

use super::*;
use crate::launch::LaunchAction::{Game, Trainer};
use crate::launch::LaunchMethod;
use crate::library::SessionEvent;
use crate::library::SessionKind;
use crate::testing::fixtures::{exited as registry_exit, started as registry_start};
use crate::testing::Script;

mod transitions;

pub(super) const PROFILE: &str = "Synthetic Quest";

pub(super) fn sid(id: &str) -> SessionId {
    SessionId::new(id)
}

pub(super) fn ctx(profile: &str, method: LaunchMethod) -> LaunchContext {
    LaunchContext::new(profile, method, true)
}

/// A mounted machine with an empty, applied registry snapshot.
pub(super) fn mounted(context: LaunchContext) -> Script<LaunchState> {
    Script::new(LaunchState::new(context))
        .step(
            LaunchIntent::Mount,
            [LaunchEffect::RequestSessionSnapshot { token: 1 }],
        )
        .step(
            LaunchIntent::SessionSnapshot {
                token: 1,
                sessions: Vec::new(),
                seq: 0,
            },
            [],
        )
}

pub(super) fn generation(script: Script<LaunchState>) -> (Script<LaunchState>, u64) {
    let mut generation = 0;
    let script = script.assert_state(|s| generation = s.generation());
    (script, generation)
}

/// Validates and starts the pending `action` of the current generation.
pub(super) fn pass_and_start(
    script: Script<LaunchState>,
    action: LaunchAction,
    session: &str,
) -> Script<LaunchState> {
    let (script, g) = generation(script);
    script
        .step(
            LaunchIntent::Validated {
                generation: g,
                outcome: ValidationOutcome::Passed,
            },
            [LaunchEffect::Start {
                generation: g,
                action,
            }],
        )
        .step(
            LaunchIntent::Started {
                generation: g,
                result: Ok(sid(session)),
            },
            [],
        )
}

/// `launchGame()` to `WaitingForTrainer` with session `session`.
pub(super) fn game_running(script: Script<LaunchState>, session: &str) -> Script<LaunchState> {
    let (script, g) = generation(script);
    let script = script.step(
        LaunchIntent::LaunchGame,
        [LaunchEffect::Validate {
            generation: g + 1,
            action: Game,
        }],
    );
    pass_and_start(script, Game, session)
}

/// `launchTrainer()` for a saved profile: readiness, validation, start.
pub(super) fn trainer_running(script: Script<LaunchState>, session: &str) -> Script<LaunchState> {
    let (script, g) = generation(script);
    let script = script
        .step(
            LaunchIntent::LaunchTrainer,
            [LaunchEffect::CheckOfflineReadiness {
                generation: g + 1,
                profile_name: PROFILE.to_owned(),
            }],
        )
        .step(
            LaunchIntent::ReadinessChecked {
                generation: g + 1,
                blocking_reasons: Some(Vec::new()),
            },
            [LaunchEffect::Validate {
                generation: g + 1,
                action: Trainer,
            }],
        );
    pass_and_start(script, Trainer, session)
}

pub(super) fn started(id: &str, profile: Option<&str>, seq: u64) -> LaunchIntent {
    LaunchIntent::Registry(registry_start(id, profile, SessionKind::Game, seq))
}

pub(super) fn exited(id: &str, seq: u64) -> LaunchIntent {
    LaunchIntent::Registry(registry_exit(id, seq))
}

fn phase(expected: LaunchPhase) -> impl FnOnce(&LaunchState) {
    move |s| assert_eq!(s.phase(), expected, "status {:?}", s.status())
}

// --- useLaunchState.test.ts -------------------------------------------------

#[test]
fn reset_session_tears_down_the_profile_sessions_and_resets_locally() {
    let script = game_running(mounted(ctx(PROFILE, LaunchMethod::ProtonRun)), "game-1")
        .assert_state(phase(LaunchPhase::WaitingForTrainer));
    script
        .step(
            LaunchIntent::ResetSession,
            [LaunchEffect::ResetSessions {
                profile_name: PROFILE.to_owned(),
            }],
        )
        .assert_state(phase(LaunchPhase::Idle))
        .into_inner();
}

#[test]
fn reset_session_resets_locally_even_when_the_backend_reset_fails() {
    // The teardown is fire-and-forget: there is no reply to fail, and the
    // local reset already happened when the effect was returned.
    let state = game_running(mounted(ctx(PROFILE, LaunchMethod::ProtonRun)), "game-1")
        .step(
            LaunchIntent::ResetSession,
            [LaunchEffect::ResetSessions {
                profile_name: PROFILE.to_owned(),
            }],
        )
        .into_inner();
    assert_eq!(state.status(), &LaunchStatus::Ready);
    assert_eq!(state.feedback(), None);
}

#[test]
fn a_reset_during_an_in_flight_launch_is_not_resurrected_by_its_result() {
    let script = mounted(ctx(PROFILE, LaunchMethod::ProtonRun))
        .step(
            LaunchIntent::LaunchGame,
            [LaunchEffect::Validate {
                generation: 1,
                action: Game,
            }],
        )
        .step(
            LaunchIntent::Validated {
                generation: 1,
                outcome: ValidationOutcome::Passed,
            },
            [LaunchEffect::Start {
                generation: 1,
                action: Game,
            }],
        )
        .step(
            LaunchIntent::ResetSession,
            [LaunchEffect::ResetSessions {
                profile_name: PROFILE.to_owned(),
            }],
        )
        .assert_state(phase(LaunchPhase::Idle));
    script
        .step(
            LaunchIntent::Started {
                generation: 1,
                result: Ok(sid("game-session-1")),
            },
            [],
        )
        .assert_state(phase(LaunchPhase::Idle))
        .assert_state(|s| assert_eq!(s.status(), &LaunchStatus::Ready))
        .into_inner();
}

#[test]
fn mounting_schedules_nothing_but_the_snapshot_request() {
    // Classic: "schedules no timers on mount". The machine has no clock; the
    // only effect of mounting is the one-shot registry snapshot.
    let effects =
        LaunchState::new(ctx(PROFILE, LaunchMethod::ProtonRun)).reduce(LaunchIntent::Mount);
    assert_eq!(effects, [LaunchEffect::RequestSessionSnapshot { token: 1 }]);
}

// --- useLaunchState.events.test.ts ------------------------------------------

#[test]
fn a_diagnostic_of_the_own_session_is_shown() {
    let state = game_running(mounted(ctx(PROFILE, LaunchMethod::ProtonRun)), "own")
        .step(
            LaunchIntent::Session {
                session: sid("own"),
                update: SessionUpdate::Diagnostic {
                    summary: "Synthetic diagnostic".into(),
                },
            },
            [],
        )
        .into_inner();
    assert_eq!(state.diagnostic(), Some("Synthetic diagnostic"));
}

#[test]
fn a_diagnostic_of_another_session_is_ignored() {
    let state = game_running(mounted(ctx(PROFILE, LaunchMethod::ProtonRun)), "own")
        .step(
            LaunchIntent::Session {
                session: sid("other-session"),
                update: SessionUpdate::Diagnostic {
                    summary: "Not ours".into(),
                },
            },
            [],
        )
        .into_inner();
    assert_eq!(state.diagnostic(), None);
    assert_eq!(state.feedback(), None);
}

#[test]
fn log_and_registry_noise_keep_the_launch_phase() {
    // Classic: `launch-complete` with a session id keeps WaitingForTrainer.
    game_running(mounted(ctx(PROFILE, LaunchMethod::ProtonRun)), "own")
        .step(started("own", Some(PROFILE), 1), [])
        .assert_state(phase(LaunchPhase::WaitingForTrainer))
        .into_inner();
}

#[test]
fn only_the_own_game_session_exit_ends_the_launch() {
    let script = game_running(mounted(ctx(PROFILE, LaunchMethod::ProtonRun)), "own")
        // An anonymous game session never counts for this profile.
        .step(started("anon", None, 1), [])
        .assert_state(|s| assert!(!s.is_game_running()))
        // Another game of the same profile marks it running.
        .step(started("other", Some(PROFILE), 2), [])
        .assert_state(|s| assert!(s.is_game_running()))
        .step(started("own", Some(PROFILE), 3), [])
        .step(exited("other", 4), [])
        .assert_state(phase(LaunchPhase::WaitingForTrainer))
        .assert_state(|s| assert!(s.is_game_running()));
    // A second same-profile game still runs when the own one exits: the
    // launch ends, the profile stays running.
    script
        .step(started("other-2", Some(PROFILE), 5), [])
        .step(exited("own", 6), [])
        .assert_state(phase(LaunchPhase::Idle))
        .assert_state(|s| {
            assert!(s.is_game_running());
            assert!(!s.can_launch_game());
        })
        .step(exited("other-2", 7), [])
        .assert_state(|s| {
            assert!(!s.is_game_running());
            assert!(s.can_launch_game());
        })
        .into_inner();
}

#[test]
fn the_profiles_running_game_survives_switching_profiles_away_and_back() {
    let script = game_running(mounted(ctx(PROFILE, LaunchMethod::ProtonRun)), "own")
        .step(started("own", Some(PROFILE), 1), [])
        .step(started("anon", None, 2), [])
        .step(started("other-profile", Some("Other Game"), 3), [])
        .assert_state(|s| assert!(s.is_game_running()))
        .step(
            LaunchIntent::SetContext(ctx("Second Profile", LaunchMethod::ProtonRun)),
            [],
        )
        .assert_state(phase(LaunchPhase::Idle))
        .assert_state(|s| {
            assert!(!s.is_game_running());
            assert!(s.can_launch_game());
        })
        .step(
            LaunchIntent::SetContext(ctx(PROFILE, LaunchMethod::ProtonRun)),
            [],
        )
        .assert_state(phase(LaunchPhase::Idle))
        .assert_state(|s| {
            assert!(s.is_game_running());
            assert!(!s.can_launch_game());
            assert_eq!(
                s.hint_text(),
                "The game is already running. You can launch the trainer directly."
            );
        });
    script
        .step(exited("own", 4), [])
        .assert_state(|s| {
            assert!(!s.is_game_running());
            assert!(s.can_launch_game());
        })
        .into_inner();
}

#[test]
fn the_profiles_game_exit_ends_a_trainer_session_after_a_reset_dropped_the_own_id() {
    let script = game_running(mounted(ctx(PROFILE, LaunchMethod::ProtonRun)), "own")
        .step(started("own", Some(PROFILE), 1), [])
        .step(LaunchIntent::Reset, [])
        .assert_state(|s| assert!(s.is_game_running()));
    trainer_running(script, "trainer")
        .assert_state(phase(LaunchPhase::SessionActive))
        .step(exited("own", 2), [])
        .assert_state(phase(LaunchPhase::Idle))
        .into_inner();
}

#[test]
fn the_own_session_exiting_before_its_start_result_ends_the_launch() {
    let script = mounted(ctx(PROFILE, LaunchMethod::ProtonRun))
        .step(
            LaunchIntent::LaunchGame,
            [LaunchEffect::Validate {
                generation: 1,
                action: Game,
            }],
        )
        .step(
            LaunchIntent::Validated {
                generation: 1,
                outcome: ValidationOutcome::Passed,
            },
            [LaunchEffect::Start {
                generation: 1,
                action: Game,
            }],
        )
        .step(started("early-exit", Some(PROFILE), 1), [])
        .step(exited("early-exit", 2), []);
    script
        .step(
            LaunchIntent::Started {
                generation: 1,
                result: Ok(sid("early-exit")),
            },
            [],
        )
        .assert_state(phase(LaunchPhase::Idle))
        .assert_state(|s| assert!(s.can_launch_game()))
        .into_inner();
}

#[test]
fn an_earlier_launchs_exit_is_ignored_and_an_absent_own_session_keeps_running() {
    // Deviation: Classic calls `launchGame()` while the profile's game still
    // runs; the machine refuses that (no double launch), so the scenario runs
    // on an unsaved profile, where only the own session is tracked.
    let script = game_running(mounted(ctx("", LaunchMethod::ProtonRun)), "own")
        .step(started("own", None, 1), [])
        .step(LaunchIntent::Reset, []);
    let script = game_running(script, "replacement")
        // The replacement's `started` has not arrived: absent, not exited.
        .assert_state(phase(LaunchPhase::WaitingForTrainer))
        .step(exited("own", 2), [])
        .assert_state(phase(LaunchPhase::WaitingForTrainer));
    script
        .step(started("replacement", None, 3), [])
        .assert_state(|s| assert!(s.is_game_running()))
        .assert_state(phase(LaunchPhase::WaitingForTrainer))
        .into_inner();
}

#[test]
fn launch_game_is_ignored_while_the_profiles_game_runs() {
    mounted(ctx(PROFILE, LaunchMethod::ProtonRun))
        .step(started("elsewhere", Some(PROFILE), 1), [])
        .step(LaunchIntent::LaunchGame, [])
        .assert_state(|s| assert_eq!(s.status(), &LaunchStatus::Ready))
        .into_inner();
}

#[test]
fn launch_trainer_is_ignored_for_native_launches() {
    let state = mounted(ctx(PROFILE, LaunchMethod::Native))
        .step(LaunchIntent::LaunchTrainer, [])
        .into_inner();
    assert!(!state.can_launch_trainer());
}
