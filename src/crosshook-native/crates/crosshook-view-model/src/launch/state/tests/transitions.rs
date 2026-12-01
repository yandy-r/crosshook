//! Every transition of the launch machine, failure and cancel paths
//! included, from scripted service results and a fake event stream.

use super::*;
use crate::launch::preview::Severity;
use crate::testing::fixtures::running;

fn issue(message: &str) -> ValidationIssue {
    ValidationIssue {
        message: message.to_owned(),
        severity: Severity::Fatal,
        code: Some("game_path_missing".to_owned()),
    }
}

fn validating_game() -> Script<LaunchState> {
    mounted(ctx(PROFILE, LaunchMethod::ProtonRun)).step(
        LaunchIntent::LaunchGame,
        [LaunchEffect::Validate {
            generation: 1,
            action: Game,
        }],
    )
}

fn stream_exit(id: &str, code: Option<i32>, signal: Option<i32>) -> LaunchIntent {
    LaunchIntent::Session {
        session: sid(id),
        update: SessionUpdate::Exited { code, signal },
    }
}

#[test]
fn the_request_decides_between_idle_and_ready() {
    let no_request = LaunchContext::new(PROFILE, LaunchMethod::ProtonRun, false);
    Script::new(LaunchState::new(no_request.clone()))
        .assert_state(|s| {
            assert_eq!(s.status(), &LaunchStatus::Idle);
            assert!(!s.can_launch_game());
            assert_eq!(
                s.status_text(),
                "Select a game executable and Proton runtime details to start the Proton launch flow."
            );
        })
        .step(LaunchIntent::LaunchGame, [])
        .step(
            LaunchIntent::SetContext(ctx(PROFILE, LaunchMethod::ProtonRun)),
            [],
        )
        .assert_state(|s| assert_eq!(s.status(), &LaunchStatus::Ready))
        .step(LaunchIntent::SetContext(no_request), [])
        .assert_state(|s| assert_eq!(s.status(), &LaunchStatus::Idle)).into_inner();
}

#[test]
fn a_blocked_game_launch_shows_its_issues_and_can_be_retried() {
    validating_game()
        .assert_state(|s| assert_eq!(s.status_text(), "Launching the game through Proton."))
        .step(
            LaunchIntent::Validated {
                generation: 1,
                outcome: ValidationOutcome::Blocked(vec![issue("Game path missing")]),
            },
            [],
        )
        .assert_state(|s| {
            assert_eq!(
                s.status(),
                &LaunchStatus::Blocked {
                    action: Game,
                    issues: vec![issue("Game path missing")]
                }
            );
            assert_eq!(
                s.feedback(),
                Some(&LaunchFeedback::Validation(issue("Game path missing")))
            );
            assert!(s.can_launch_game());
        })
        .step(
            LaunchIntent::LaunchGame,
            [LaunchEffect::Validate {
                generation: 2,
                action: Game,
            }],
        )
        .assert_state(|s| assert_eq!(s.feedback(), None))
        .into_inner();
}

#[test]
fn a_failed_validation_call_returns_to_ready_with_runtime_feedback() {
    validating_game()
        .step(
            LaunchIntent::Validated {
                generation: 1,
                outcome: ValidationOutcome::Failed("backend unavailable".into()),
            },
            [],
        )
        .assert_state(|s| {
            assert_eq!(s.status(), &LaunchStatus::Ready);
            assert_eq!(
                s.feedback(),
                Some(&LaunchFeedback::Runtime("backend unavailable".into()))
            );
        })
        .into_inner();
}

#[test]
fn a_failed_start_returns_to_ready_with_runtime_feedback() {
    validating_game()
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
        .assert_state(|s| {
            assert_eq!(s.status(), &LaunchStatus::Starting { action: Game });
            assert!(s.is_busy());
        })
        .step(
            LaunchIntent::Started {
                generation: 1,
                result: Err("spawn failed".into()),
            },
            [],
        )
        .assert_state(|s| {
            assert_eq!(s.status(), &LaunchStatus::Ready);
            assert_eq!(
                s.feedback(),
                Some(&LaunchFeedback::Runtime("spawn failed".into()))
            );
        })
        .into_inner();
}

#[test]
fn results_of_an_older_generation_are_ignored() {
    validating_game()
        .step(LaunchIntent::Reset, [])
        .step(
            LaunchIntent::Validated {
                generation: 1,
                outcome: ValidationOutcome::Passed,
            },
            [],
        )
        .step(
            LaunchIntent::ReadinessChecked {
                generation: 1,
                blocking_reasons: None,
            },
            [],
        )
        .step(
            LaunchIntent::Started {
                generation: 1,
                result: Ok(sid("late")),
            },
            [],
        )
        .assert_state(|s| assert_eq!(s.status(), &LaunchStatus::Ready))
        .into_inner();
}

#[test]
fn a_result_for_the_wrong_step_is_ignored() {
    validating_game()
        .step(
            LaunchIntent::Started {
                generation: 1,
                result: Ok(sid("too-early")),
            },
            [],
        )
        .assert_state(|s| assert_eq!(s.status(), &LaunchStatus::Validating { action: Game }))
        .into_inner();
}

#[test]
fn a_native_game_runs_without_a_trainer_step() {
    let script = game_running(mounted(ctx(PROFILE, LaunchMethod::Native)), "native");
    script
        .assert_state(|s| {
            assert_eq!(s.phase(), LaunchPhase::SessionActive);
            assert!(matches!(
                s.status(),
                LaunchStatus::Running {
                    trainer: TrainerState::Unavailable,
                    ..
                }
            ));
            assert!(!s.can_launch_trainer());
            assert_eq!(s.status_text(), "Native game session is active.");
        })
        .into_inner();
}

#[test]
fn the_game_exit_from_the_stream_carries_code_signal_and_diagnostic() {
    game_running(mounted(ctx(PROFILE, LaunchMethod::ProtonRun)), "own")
        .step(started("own", Some(PROFILE), 1), [])
        .step(
            LaunchIntent::Session {
                session: sid("own"),
                update: SessionUpdate::Diagnostic {
                    summary: "Crashed with SIGSEGV".into(),
                },
            },
            [],
        )
        .step(stream_exit("own", None, Some(11)), [])
        .assert_state(|s| {
            assert_eq!(
                s.status(),
                &LaunchStatus::Exited {
                    session: Some(sid("own")),
                    code: None,
                    signal: Some(11),
                    diagnostic: Some("Crashed with SIGSEGV".into()),
                }
            );
            assert_eq!(s.phase(), LaunchPhase::Idle);
        })
        // The registry exit follows: nothing changes.
        .step(exited("own", 2), [])
        .assert_state(|s| assert!(s.can_launch_game()))
        .into_inner();
}

#[test]
fn a_registry_exit_first_is_completed_by_the_stream() {
    game_running(mounted(ctx(PROFILE, LaunchMethod::ProtonRun)), "own")
        .step(started("own", Some(PROFILE), 1), [])
        .step(exited("own", 2), [])
        .step(stream_exit("own", Some(3), None), [])
        .step(
            LaunchIntent::Session {
                session: sid("own"),
                update: SessionUpdate::Diagnostic {
                    summary: "late".into(),
                },
            },
            [],
        )
        .assert_state(|s| {
            assert_eq!(
                s.status(),
                &LaunchStatus::Exited {
                    session: Some(sid("own")),
                    code: Some(3),
                    signal: None,
                    diagnostic: Some("late".into()),
                }
            );
        })
        .into_inner();
}

#[test]
fn a_blocked_offline_readiness_keeps_waiting_for_the_trainer() {
    let script = game_running(mounted(ctx(PROFILE, LaunchMethod::ProtonRun)), "own");
    script
        .step(
            LaunchIntent::LaunchTrainer,
            [LaunchEffect::CheckOfflineReadiness {
                generation: 2,
                profile_name: PROFILE.into(),
            }],
        )
        .assert_state(|s| assert_eq!(s.phase(), LaunchPhase::TrainerLaunching))
        .step(
            LaunchIntent::ReadinessChecked {
                generation: 2,
                blocking_reasons: Some(vec!["trainer missing".into(), "no cache".into()]),
            },
            [],
        )
        .assert_state(|s| {
            assert_eq!(s.phase(), LaunchPhase::WaitingForTrainer);
            let Some(LaunchFeedback::Validation(issue)) = s.feedback() else {
                panic!("validation feedback expected");
            };
            assert_eq!(
                issue.message,
                "Offline readiness blocked: trainer missing, no cache"
            );
        })
        .into_inner();
}

#[test]
fn a_failed_readiness_check_still_validates() {
    game_running(mounted(ctx(PROFILE, LaunchMethod::ProtonRun)), "own")
        .step(
            LaunchIntent::LaunchTrainer,
            [LaunchEffect::CheckOfflineReadiness {
                generation: 2,
                profile_name: PROFILE.into(),
            }],
        )
        .step(
            LaunchIntent::ReadinessChecked {
                generation: 2,
                blocking_reasons: None,
            },
            [LaunchEffect::Validate {
                generation: 2,
                action: Trainer,
            }],
        )
        .into_inner();
}

#[test]
fn a_blocked_trainer_returns_to_waiting_and_can_retry() {
    let script = game_running(mounted(ctx("", LaunchMethod::ProtonRun)), "own");
    script
        // Unsaved profile: no readiness check.
        .step(
            LaunchIntent::LaunchTrainer,
            [LaunchEffect::Validate {
                generation: 2,
                action: Trainer,
            }],
        )
        .step(
            LaunchIntent::Validated {
                generation: 2,
                outcome: ValidationOutcome::Blocked(vec![issue("Trainer missing")]),
            },
            [],
        )
        .assert_state(|s| {
            assert_eq!(s.phase(), LaunchPhase::WaitingForTrainer);
            assert!(s.can_launch_trainer());
        })
        .step(
            LaunchIntent::LaunchTrainer,
            [LaunchEffect::Validate {
                generation: 3,
                action: Trainer,
            }],
        )
        .step(
            LaunchIntent::Validated {
                generation: 3,
                outcome: ValidationOutcome::Passed,
            },
            [LaunchEffect::Start {
                generation: 3,
                action: Trainer,
            }],
        )
        .step(
            LaunchIntent::Started {
                generation: 3,
                result: Err("trainer spawn failed".into()),
            },
            [],
        )
        .assert_state(|s| assert_eq!(s.phase(), LaunchPhase::WaitingForTrainer))
        .into_inner();
}

#[test]
fn the_trainer_attaches_and_detaches_under_the_running_game() {
    let script = game_running(mounted(ctx(PROFILE, LaunchMethod::ProtonRun)), "own")
        .step(started("own", Some(PROFILE), 1), []);
    trainer_running(script, "trainer")
        .assert_state(|s| {
            assert_eq!(
                s.status(),
                &LaunchStatus::Running {
                    game: GameTracking::Own {
                        session: sid("own"),
                        observed: true
                    },
                    trainer: TrainerState::Running {
                        session: sid("trainer")
                    },
                }
            );
            assert_eq!(s.phase(), LaunchPhase::SessionActive);
            assert!(!s.can_launch_trainer());
        })
        .step(stream_exit("trainer", Some(0), None), [])
        .assert_state(|s| {
            assert!(matches!(
                s.status(),
                LaunchStatus::Running {
                    trainer: TrainerState::Exited {
                        session: _,
                        code: Some(0),
                        signal: None
                    },
                    ..
                }
            ));
            assert_eq!(s.phase(), LaunchPhase::WaitingForTrainer);
            assert!(s.can_launch_trainer());
        })
        .into_inner();
}

#[test]
fn a_linked_trainer_cancelled_with_its_game_ends_with_the_game() {
    let script = game_running(mounted(ctx(PROFILE, LaunchMethod::ProtonRun)), "own")
        .step(started("own", Some(PROFILE), 1), []);
    trainer_running(script, "trainer")
        .step(
            LaunchIntent::Registry(crate::testing::fixtures::started(
                "trainer",
                Some(PROFILE),
                SessionKind::Trainer,
                2,
            )),
            [],
        )
        // The registry cancels linked children: the trainer exits first.
        .step(exited("trainer", 3), [])
        .assert_state(|s| assert_eq!(s.phase(), LaunchPhase::WaitingForTrainer))
        .step(exited("own", 4), [])
        .assert_state(|s| {
            assert!(matches!(s.status(), LaunchStatus::Exited { .. }));
            assert!(s.can_launch_game());
        })
        .into_inner();
}

#[test]
fn a_trainer_launched_without_a_game_ends_with_its_exit() {
    trainer_running(mounted(ctx(PROFILE, LaunchMethod::ProtonRun)), "trainer")
        .assert_state(|s| assert_eq!(s.phase(), LaunchPhase::SessionActive))
        .step(stream_exit("trainer", Some(0), None), [])
        .assert_state(|s| assert_eq!(s.status(), &LaunchStatus::Ready))
        .into_inner();
}

#[test]
fn a_resync_refetches_and_a_snapshot_without_the_game_ends_it() {
    game_running(mounted(ctx(PROFILE, LaunchMethod::ProtonRun)), "own")
        .step(started("own", Some(PROFILE), 1), [])
        .step(
            LaunchIntent::Registry(SessionEvent::Resync),
            [LaunchEffect::RequestSessionSnapshot { token: 2 }],
        )
        .assert_state(|s| assert_eq!(s.phase(), LaunchPhase::WaitingForTrainer))
        // A stale reply is ignored.
        .step(
            LaunchIntent::SessionSnapshot {
                token: 1,
                sessions: Vec::new(),
                seq: 9,
            },
            [],
        )
        .assert_state(|s| assert_eq!(s.phase(), LaunchPhase::WaitingForTrainer))
        .step(
            LaunchIntent::SessionSnapshot {
                token: 2,
                sessions: vec![running("unrelated", None, SessionKind::Game)],
                seq: 9,
            },
            [],
        )
        .assert_state(|s| {
            assert_eq!(
                s.status(),
                &LaunchStatus::Exited {
                    session: Some(sid("own")),
                    code: None,
                    signal: None,
                    diagnostic: None
                }
            );
        })
        .into_inner();
}

#[test]
fn an_exited_game_can_launch_again() {
    let script = game_running(mounted(ctx(PROFILE, LaunchMethod::ProtonRun)), "own")
        .step(stream_exit("own", Some(0), None), []);
    game_running(script, "second")
        .assert_state(|s| {
            assert!(matches!(
                s.status(),
                LaunchStatus::Running {
                    game: GameTracking::Own { .. },
                    ..
                }
            ));
        })
        .into_inner();
}

#[test]
fn a_result_of_a_launch_replaced_after_reset_is_ignored() {
    validating_game()
        .step(LaunchIntent::Reset, [])
        .step(
            LaunchIntent::LaunchGame,
            [LaunchEffect::Validate {
                generation: 3,
                action: Game,
            }],
        )
        // The first launch's late answer must not drive the second one.
        .step(
            LaunchIntent::Validated {
                generation: 1,
                outcome: ValidationOutcome::Passed,
            },
            [],
        )
        .assert_state(|s| assert_eq!(s.status(), &LaunchStatus::Validating { action: Game }))
        .step(
            LaunchIntent::Validated {
                generation: 3,
                outcome: ValidationOutcome::Passed,
            },
            [LaunchEffect::Start {
                generation: 3,
                action: Game,
            }],
        )
        .into_inner();
}

#[test]
fn a_blocked_retry_ignores_the_first_attempts_result() {
    validating_game()
        .step(
            LaunchIntent::Validated {
                generation: 1,
                outcome: ValidationOutcome::Blocked(vec![issue("Game path missing")]),
            },
            [],
        )
        .step(
            LaunchIntent::LaunchGame,
            [LaunchEffect::Validate {
                generation: 2,
                action: Game,
            }],
        )
        .step(
            LaunchIntent::Validated {
                generation: 1,
                outcome: ValidationOutcome::Passed,
            },
            [],
        )
        .assert_state(|s| assert_eq!(s.status(), &LaunchStatus::Validating { action: Game }))
        .into_inner();
}

#[test]
fn a_crash_reported_before_the_start_result_keeps_its_diagnostic() {
    validating_game()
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
            LaunchIntent::Session {
                session: sid("crash"),
                update: SessionUpdate::Diagnostic {
                    summary: "Crashed with SIGSEGV".into(),
                },
            },
            [],
        )
        .step(stream_exit("crash", None, Some(11)), [])
        .step(exited("crash", 1), [])
        .step(
            LaunchIntent::Started {
                generation: 1,
                result: Ok(sid("crash")),
            },
            [],
        )
        .assert_state(|s| {
            assert_eq!(
                s.status(),
                &LaunchStatus::Exited {
                    session: Some(sid("crash")),
                    code: None,
                    signal: Some(11),
                    diagnostic: Some("Crashed with SIGSEGV".into()),
                }
            );
            assert_eq!(s.diagnostic(), Some("Crashed with SIGSEGV"));
        })
        .into_inner();
}

#[test]
fn a_trainer_without_a_game_that_exits_before_its_result_returns_to_ready() {
    mounted(ctx("", LaunchMethod::ProtonRun))
        .step(
            LaunchIntent::LaunchTrainer,
            [LaunchEffect::Validate {
                generation: 1,
                action: Trainer,
            }],
        )
        .step(
            LaunchIntent::Validated {
                generation: 1,
                outcome: ValidationOutcome::Passed,
            },
            [LaunchEffect::Start {
                generation: 1,
                action: Trainer,
            }],
        )
        .step(stream_exit("trainer", Some(1), None), [])
        .step(
            LaunchIntent::Started {
                generation: 1,
                result: Ok(sid("trainer")),
            },
            [],
        )
        .assert_state(|s| assert_eq!(s.status(), &LaunchStatus::Ready))
        .into_inner();
}

#[test]
fn a_trainer_registry_exit_first_is_completed_by_its_stream() {
    let script = game_running(mounted(ctx(PROFILE, LaunchMethod::ProtonRun)), "own")
        .step(started("own", Some(PROFILE), 1), []);
    trainer_running(script, "trainer")
        .step(exited("trainer", 2), [])
        .step(
            LaunchIntent::Session {
                session: sid("trainer"),
                update: SessionUpdate::Diagnostic {
                    summary: "Trainer crashed".into(),
                },
            },
            [],
        )
        .step(stream_exit("trainer", None, Some(6)), [])
        .assert_state(|s| {
            assert_eq!(
                s.status(),
                &LaunchStatus::Running {
                    game: GameTracking::Own {
                        session: sid("own"),
                        observed: true
                    },
                    trainer: TrainerState::Exited {
                        session: sid("trainer"),
                        code: None,
                        signal: Some(6)
                    },
                }
            );
            assert_eq!(
                s.feedback(),
                Some(&LaunchFeedback::Diagnostic("Trainer crashed".into()))
            );
        })
        .into_inner();
}

#[test]
fn an_unlinked_trainer_outlives_a_game_started_after_it() {
    trainer_running(mounted(ctx(PROFILE, LaunchMethod::ProtonRun)), "trainer")
        .step(started("later-game", Some(PROFILE), 1), [])
        .step(exited("later-game", 2), [])
        .assert_state(|s| {
            assert_eq!(
                s.status(),
                &LaunchStatus::Running {
                    game: GameTracking::Profile {
                        observed: false,
                        trainer_linked: false
                    },
                    trainer: TrainerState::Running {
                        session: sid("trainer")
                    },
                }
            );
            assert!(!s.can_launch_trainer());
        })
        .step(stream_exit("trainer", Some(0), None), [])
        .assert_state(|s| assert_eq!(s.status(), &LaunchStatus::Ready))
        .into_inner();
}
