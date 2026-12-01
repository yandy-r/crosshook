//! A trainer step still in flight when its game exits (YAN-2691): the
//! pending start survives as a top-level trainer launch and its result is
//! adopted as an unlinked, profile-tracked trainer, unless a reset or a
//! profile switch invalidated it.

use super::*;
use crate::launch::preview::Severity;

/// The own game `own` runs (seen live) and a trainer launch waits for its
/// readiness check.
fn trainer_validating() -> (Script<LaunchState>, u64) {
    let script = game_running(mounted(ctx(PROFILE, LaunchMethod::ProtonRun)), "own")
        .step(started("own", Some(PROFILE), 1), []);
    let (script, g) = generation(script);
    let script = script.step(
        LaunchIntent::LaunchTrainer,
        [LaunchEffect::CheckOfflineReadiness {
            generation: g + 1,
            profile_name: PROFILE.to_owned(),
        }],
    );
    (script, g + 1)
}

/// As [`trainer_validating`], with the trainer accepted and spawning.
fn trainer_starting() -> (Script<LaunchState>, u64) {
    let (script, g) = trainer_validating();
    let script = script
        .step(
            LaunchIntent::ReadinessChecked {
                generation: g,
                blocking_reasons: Some(Vec::new()),
            },
            [LaunchEffect::Validate {
                generation: g,
                action: Trainer,
            }],
        )
        .step(
            LaunchIntent::Validated {
                generation: g,
                outcome: ValidationOutcome::Passed,
            },
            [LaunchEffect::Start {
                generation: g,
                action: Trainer,
            }],
        );
    (script, g)
}

fn trainer_registered(seq: u64) -> LaunchIntent {
    LaunchIntent::Registry(crate::testing::fixtures::started(
        "trainer",
        Some(PROFILE),
        SessionKind::Trainer,
        seq,
    ))
}

fn trainer_started(generation: u64) -> LaunchIntent {
    LaunchIntent::Started {
        generation,
        result: Ok(sid("trainer")),
    }
}

fn stream(id: &str, update: SessionUpdate) -> LaunchIntent {
    LaunchIntent::Session {
        session: sid(id),
        update,
    }
}

/// The trainer runs on its own: unlinked, tracked through the profile.
fn unlinked_trainer_running(s: &LaunchState) {
    assert_eq!(
        s.status(),
        &LaunchStatus::Running {
            game: GameTracking::Profile {
                observed: false,
                trainer_linked: false,
            },
            trainer: TrainerState::Running {
                session: sid("trainer"),
            },
        }
    );
    assert_eq!(s.phase(), LaunchPhase::SessionActive);
    assert!(!s.can_launch_trainer());
}

#[test]
fn a_trainer_started_after_its_game_exited_is_tracked() {
    // Replay: game exit → trainer registry start → trainer `Started`.
    let (script, g) = trainer_starting();
    script
        .step(exited("own", 2), [])
        .assert_state(|s| {
            assert_eq!(s.status(), &LaunchStatus::Starting { action: Trainer });
            assert_eq!(s.phase(), LaunchPhase::TrainerLaunching);
            assert!(!s.can_launch_trainer());
            assert!(!s.can_launch_game());
        })
        .step(trainer_registered(3), [])
        .step(trainer_started(g), [])
        .assert_state(unlinked_trainer_running)
        .step(
            stream(
                "trainer",
                SessionUpdate::Diagnostic {
                    summary: "Trainer crashed".into(),
                },
            ),
            [],
        )
        .assert_state(|s| {
            assert_eq!(
                s.feedback(),
                Some(&LaunchFeedback::Diagnostic("Trainer crashed".into()))
            );
        })
        .step(
            stream(
                "trainer",
                SessionUpdate::Exited {
                    code: Some(1),
                    signal: None,
                },
            ),
            [],
        )
        .assert_state(|s| assert_eq!(s.status(), &LaunchStatus::Ready))
        .into_inner();
}

#[test]
fn a_trainer_registered_after_its_started_result_is_still_tracked() {
    let (script, g) = trainer_starting();
    script
        .step(exited("own", 2), [])
        .step(trainer_started(g), [])
        .assert_state(unlinked_trainer_running)
        .step(trainer_registered(3), [])
        .assert_state(unlinked_trainer_running)
        .into_inner();
}

#[test]
fn a_game_stream_exit_during_trainer_validation_keeps_the_trainer_launch() {
    let (script, g) = trainer_validating();
    script
        .step(
            stream(
                "own",
                SessionUpdate::Exited {
                    code: Some(0),
                    signal: None,
                },
            ),
            [],
        )
        .assert_state(|s| {
            assert_eq!(s.status(), &LaunchStatus::Validating { action: Trainer });
        })
        // The registry exit that follows belongs to the gone game.
        .step(exited("own", 2), [])
        .assert_state(|s| {
            assert_eq!(s.status(), &LaunchStatus::Validating { action: Trainer });
        })
        .step(
            LaunchIntent::ReadinessChecked {
                generation: g,
                blocking_reasons: Some(Vec::new()),
            },
            [LaunchEffect::Validate {
                generation: g,
                action: Trainer,
            }],
        )
        .step(
            LaunchIntent::Validated {
                generation: g,
                outcome: ValidationOutcome::Passed,
            },
            [LaunchEffect::Start {
                generation: g,
                action: Trainer,
            }],
        )
        .assert_state(|s| assert_eq!(s.status(), &LaunchStatus::Starting { action: Trainer }))
        .step(trainer_registered(3), [])
        .step(trainer_started(g), [])
        .assert_state(unlinked_trainer_running)
        .into_inner();
}

#[test]
fn a_snapshot_without_the_game_during_a_trainer_start_keeps_the_start() {
    let (script, g) = trainer_starting();
    script
        .step(
            LaunchIntent::Registry(SessionEvent::Resync),
            [LaunchEffect::RequestSessionSnapshot { token: 2 }],
        )
        .step(
            LaunchIntent::SessionSnapshot {
                token: 2,
                sessions: Vec::new(),
                seq: 5,
            },
            [],
        )
        .assert_state(|s| assert_eq!(s.status(), &LaunchStatus::Starting { action: Trainer }))
        .step(trainer_started(g), [])
        .assert_state(unlinked_trainer_running)
        .into_inner();
}

#[test]
fn the_exited_games_diagnostic_stays_visible_while_the_trainer_starts() {
    let (script, g) = trainer_starting();
    script
        .step(
            stream(
                "own",
                SessionUpdate::Diagnostic {
                    summary: "Game crashed".into(),
                },
            ),
            [],
        )
        .step(exited("own", 2), [])
        .assert_state(|s| {
            assert_eq!(s.status(), &LaunchStatus::Starting { action: Trainer });
            assert_eq!(
                s.feedback(),
                Some(&LaunchFeedback::Diagnostic("Game crashed".into()))
            );
        })
        .step(trainer_started(g), [])
        .assert_state(|s| {
            unlinked_trainer_running(s);
            assert_eq!(
                s.feedback(),
                Some(&LaunchFeedback::Diagnostic("Game crashed".into()))
            );
        })
        .into_inner();
}

#[test]
fn a_reset_during_the_pending_start_discards_its_result() {
    let (script, g) = trainer_starting();
    script
        .step(exited("own", 2), [])
        .step(LaunchIntent::Reset, [])
        .assert_state(|s| assert_eq!(s.status(), &LaunchStatus::Ready))
        .step(trainer_registered(3), [])
        .step(trainer_started(g), [])
        .assert_state(|s| {
            assert_eq!(s.status(), &LaunchStatus::Ready);
            assert!(s.can_launch_trainer());
        })
        .into_inner();
}

#[test]
fn a_profile_switch_during_the_pending_start_discards_its_result() {
    let (script, g) = trainer_starting();
    script
        .step(exited("own", 2), [])
        .step(
            LaunchIntent::SetContext(ctx("Other Quest", LaunchMethod::ProtonRun)),
            [],
        )
        .assert_state(|s| assert_eq!(s.status(), &LaunchStatus::Ready))
        .step(trainer_registered(3), [])
        .step(trainer_started(g), [])
        .assert_state(|s| assert_eq!(s.status(), &LaunchStatus::Ready))
        .into_inner();
}

#[test]
fn a_failed_trainer_start_after_the_game_exited_returns_to_ready() {
    let (script, g) = trainer_starting();
    script
        .step(exited("own", 2), [])
        .step(
            LaunchIntent::Started {
                generation: g,
                result: Err("trainer spawn failed".into()),
            },
            [],
        )
        .assert_state(|s| {
            assert_eq!(s.status(), &LaunchStatus::Ready);
            assert_eq!(
                s.feedback(),
                Some(&LaunchFeedback::Runtime("trainer spawn failed".into()))
            );
            assert!(s.can_launch_game());
            assert!(s.can_launch_trainer());
        })
        .into_inner();
}

#[test]
fn a_trainer_that_exits_before_its_result_after_the_game_returns_to_ready() {
    let (script, g) = trainer_starting();
    script
        .step(exited("own", 2), [])
        .step(trainer_registered(3), [])
        .step(exited("trainer", 4), [])
        .step(trainer_started(g), [])
        .assert_state(|s| assert_eq!(s.status(), &LaunchStatus::Ready))
        .into_inner();
}

#[test]
fn a_game_exit_without_a_pending_trainer_still_ends_the_launch() {
    let script = game_running(mounted(ctx(PROFILE, LaunchMethod::ProtonRun)), "own")
        .step(started("own", Some(PROFILE), 1), []);
    trainer_running(script, "trainer")
        .step(exited("own", 2), [])
        .assert_state(|s| assert!(matches!(s.status(), LaunchStatus::Exited { .. })))
        .into_inner();
}

#[test]
fn a_stream_exit_and_start_before_the_registry_exit_keep_the_trainer() {
    let (script, g) = trainer_starting();
    script
        .step(
            stream(
                "own",
                SessionUpdate::Exited {
                    code: Some(0),
                    signal: None,
                },
            ),
            [],
        )
        .step(trainer_registered(2), [])
        .step(trainer_started(g), [])
        .assert_state(|s| {
            assert!(matches!(
                s.status(),
                LaunchStatus::Running {
                    game: GameTracking::Profile {
                        trainer_linked: false,
                        ..
                    },
                    trainer: TrainerState::Running { .. },
                }
            ));
            assert!(!s.can_launch_trainer());
        })
        // The registry drops the game only now.
        .step(exited("own", 3), [])
        .assert_state(unlinked_trainer_running)
        .into_inner();
}

#[test]
fn a_late_diagnostic_of_the_exited_game_is_shown() {
    let (script, g) = trainer_starting();
    script
        .step(exited("own", 2), [])
        .step(
            stream(
                "own",
                SessionUpdate::Diagnostic {
                    summary: "Game crashed".into(),
                },
            ),
            [],
        )
        .step(
            stream(
                "own",
                SessionUpdate::Exited {
                    code: None,
                    signal: Some(11),
                },
            ),
            [],
        )
        .step(trainer_started(g), [])
        .assert_state(|s| {
            unlinked_trainer_running(s);
            assert_eq!(
                s.feedback(),
                Some(&LaunchFeedback::Diagnostic("Game crashed".into()))
            );
        })
        .into_inner();
}

#[test]
fn a_blocked_trainer_after_the_game_exited_is_blocked_with_nothing_running() {
    let (script, g) = trainer_validating();
    let issue = ValidationIssue {
        message: "Trainer path missing".into(),
        severity: Severity::Fatal,
        code: None,
    };
    script
        .step(exited("own", 2), [])
        .step(
            LaunchIntent::ReadinessChecked {
                generation: g,
                blocking_reasons: None,
            },
            [LaunchEffect::Validate {
                generation: g,
                action: Trainer,
            }],
        )
        .step(
            LaunchIntent::Validated {
                generation: g,
                outcome: ValidationOutcome::Blocked(vec![issue.clone()]),
            },
            [],
        )
        .assert_state(|s| {
            assert_eq!(
                s.status(),
                &LaunchStatus::Blocked {
                    action: Trainer,
                    issues: vec![issue.clone()],
                }
            );
            assert!(s.can_launch_game());
            assert!(s.can_launch_trainer());
        })
        .into_inner();
}

#[test]
fn a_trainer_cancelled_with_its_game_after_its_result_returns_to_ready() {
    // The trainer registered while the game was live, so the registry linked
    // it and cancels it with the game; its exit arrives after `Started`.
    let (script, g) = trainer_starting();
    script
        .step(trainer_registered(2), [])
        .step(exited("own", 3), [])
        .step(trainer_started(g), [])
        .assert_state(unlinked_trainer_running)
        .step(exited("trainer", 4), [])
        .assert_state(|s| {
            assert_eq!(s.status(), &LaunchStatus::Ready);
            assert!(s.can_launch_game());
        })
        .into_inner();
}

#[test]
fn an_unlinked_trainer_exiting_before_the_games_registry_exit_returns_to_ready() {
    let (script, g) = trainer_starting();
    script
        .step(
            stream(
                "own",
                SessionUpdate::Exited {
                    code: Some(0),
                    signal: None,
                },
            ),
            [],
        )
        .step(trainer_registered(2), [])
        .step(trainer_started(g), [])
        .assert_state(unlinked_trainer_running)
        .step(
            stream(
                "trainer",
                SessionUpdate::Exited {
                    code: Some(0),
                    signal: None,
                },
            ),
            [],
        )
        .step(exited("own", 3), [])
        .assert_state(|s| assert_eq!(s.status(), &LaunchStatus::Ready))
        .into_inner();
}

#[test]
fn a_late_game_diagnostic_keeps_a_trainer_start_error_visible() {
    let (script, g) = trainer_starting();
    script
        .step(exited("own", 2), [])
        .step(
            LaunchIntent::Started {
                generation: g,
                result: Err("trainer spawn failed".into()),
            },
            [],
        )
        .step(
            stream(
                "own",
                SessionUpdate::Diagnostic {
                    summary: "Game crashed".into(),
                },
            ),
            [],
        )
        .assert_state(|s| {
            assert_eq!(s.status(), &LaunchStatus::Ready);
            assert_eq!(
                s.feedback(),
                Some(&LaunchFeedback::Runtime("trainer spawn failed".into()))
            );
        })
        .into_inner();
}
