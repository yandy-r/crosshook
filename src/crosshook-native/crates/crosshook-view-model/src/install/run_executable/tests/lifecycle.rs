use super::*;

#[test]
fn run_asks_for_confirmation_then_validates_and_starts() {
    let _ = Script::new(filled())
        .step(I::RunPressed, [E::ConfirmStart])
        .assert_state(|m| assert_eq!(m.stage(), S::Idle, "the dialog is the screen's"))
        .step(
            I::StartConfirmed,
            [E::Validate {
                generation: 1,
                request: request(),
            }],
        )
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Preparing);
            assert!(m.is_running());
            assert!(!m.can_start());
            assert_eq!(m.status_text(), "Validating...");
            assert_eq!(m.action_label(), "Validating...");
            assert_eq!(m.stage_label(), "Preparing");
            assert_eq!(m.pipeline_phase(), LaunchPhase::GameLaunching);
        })
        .step(
            I::Validated {
                generation: 1,
                outcome: V::Passed,
            },
            [E::Start {
                generation: 1,
                request: request(),
            }],
        )
        .step(started_intent(1, RUN), [])
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Running);
            assert_eq!(m.run_id(), Some(RUN));
            assert_eq!(m.log_path(), Some("/logs/run-executable.log"));
            assert_eq!(m.resolved_prefix_path(), Some("/prefixes/_run-adhoc/setup"));
            assert_eq!(m.status_text(), "Running executable...");
            assert_eq!(m.hint_text(), "Live output is shown below.");
            assert!(m.log_visible());
            assert!(!m.has_output());
            assert!(m.can_cancel());
        })
        .step(
            I::Output {
                run_id: RUN.to_owned(),
            },
            [],
        )
        .assert_state(|m| assert!(m.has_output()))
        .step(
            I::Finished {
                run_id: RUN.to_owned(),
                completion: Some(RunCompletion {
                    code: Some(0),
                    signal: None,
                }),
            },
            [],
        )
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Succeeded);
            assert_eq!(m.status_text(), "Executable launched.");
            assert_eq!(
                m.hint_text(),
                "The executable finished. Review the log for details."
            );
            assert_eq!(m.stage_label(), "Complete");
            assert_eq!(m.error(), None);
            assert!(!m.is_running());
            assert!(!m.can_cancel());
            assert!(m.can_start());
            assert!(m.log_visible(), "the output stays after the run");
            assert_eq!(m.pipeline_phase(), LaunchPhase::Idle);
        });
}

#[test]
fn a_rejected_validation_lands_on_its_field_and_a_failed_one_is_general() {
    let _ = Script::new(filled())
        .step(
            I::StartConfirmed,
            [E::Validate {
                generation: 1,
                request: request(),
            }],
        )
        .step(
            I::Validated {
                generation: 1,
                outcome: V::Invalid(RunValidationError::ProtonPathMissing),
            },
            [],
        )
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Idle);
            assert_eq!(
                m.field_error(RunField::ProtonPath),
                Some("The Proton path does not exist.")
            );
            assert_eq!(m.general_error(), None);
            assert!(m.can_start());
        })
        // Editing the field clears its error.
        .step(
            I::SetField {
                field: RunField::ProtonPath,
                value: "/other/proton".to_owned(),
            },
            [E::Preview {
                seq: 3,
                request: form(EXE, "/other/proton"),
            }],
        )
        .assert_state(|m| assert_eq!(m.field_error(RunField::ProtonPath), None))
        .step(
            I::StartConfirmed,
            [E::Validate {
                generation: 2,
                request: form(EXE, "/other/proton"),
            }],
        )
        .step(
            I::Validated {
                generation: 2,
                outcome: V::Failed(error(ServiceErrorKind::Unavailable, "no runtime")),
            },
            [],
        )
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Idle);
            assert_eq!(m.general_error(), Some("no runtime"));
            assert_eq!(m.error(), None, "validation is not a run error");
        });
}

#[test]
fn a_run_that_ends_unsuccessfully_fails_with_its_status() {
    for (completion, message) in [
        (
            RunCompletion {
                code: Some(3),
                signal: None,
            },
            "Run process exited with code 3.",
        ),
        (
            RunCompletion {
                code: None,
                signal: Some(9),
            },
            "Run process was terminated by signal 9.",
        ),
        (
            RunCompletion {
                code: None,
                signal: None,
            },
            "Run process ended without an exit status.",
        ),
    ] {
        let mut model = running();
        let _ = model.reduce(I::Output {
            run_id: RUN.to_owned(),
        });
        assert_eq!(
            model.reduce(I::Finished {
                run_id: RUN.to_owned(),
                completion: Some(completion),
            }),
            vec![]
        );
        assert_eq!(model.stage(), S::Failed);
        assert_eq!(model.error(), Some(message));
        assert_eq!(model.status_text(), "", "the banner holds the detail");
        assert_eq!(
            model.hint_text(),
            "Review the output below and the run log for details."
        );
        assert_eq!(model.stage_label(), "Failed");
        assert!(model.can_start());
        assert!(model.log_visible(), "the output stays after a failure");
        assert_eq!(model.log_path(), Some("/logs/run-executable.log"));
    }
    // No completion at all (the job ended before it could report).
    let mut model = running();
    let _ = model.reduce(I::Finished {
        run_id: RUN.to_owned(),
        completion: None,
    });
    assert_eq!(model.stage(), S::Failed);
    assert_eq!(
        model.error(),
        Some("Run process ended without an exit status.")
    );
}

#[test]
fn a_foreign_run_never_lands_on_the_tracked_one() {
    let mut model = running();
    assert_eq!(
        model.reduce(I::Output {
            run_id: "someone-else".to_owned()
        }),
        vec![]
    );
    assert!(!model.has_output());
    assert_eq!(
        model.reduce(I::Finished {
            run_id: "someone-else".to_owned(),
            completion: Some(RunCompletion {
                code: Some(1),
                signal: None
            }),
        }),
        vec![]
    );
    assert_eq!(model.stage(), S::Running);
    assert_eq!(model.error(), None);
    // Before any run is tracked, nothing applies either.
    let mut idle = filled();
    let _ = idle.reduce(I::Output {
        run_id: RUN.to_owned(),
    });
    assert!(!idle.log_visible());
}

#[test]
fn a_busy_start_keeps_cancel_and_stop_usable_and_then_allows_a_new_run() {
    let busy = I::StartFinished {
        generation: 1,
        result: Err(RunStartError::Busy),
    };
    let _ = Script::new(filled())
        .step(
            I::StartConfirmed,
            [E::Validate {
                generation: 1,
                request: request(),
            }],
        )
        .step(
            I::Validated {
                generation: 1,
                outcome: V::Passed,
            },
            [E::Start {
                generation: 1,
                request: request(),
            }],
        )
        .step(busy.clone(), [])
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Busy);
            assert_eq!(m.error(), None);
            assert!(m.can_cancel());
            assert!(!m.can_start());
            assert!(!m.is_running());
            assert_eq!(
                m.status_text(),
                "A run started earlier in this window is still active."
            );
            assert_eq!(m.hint_text(), "Cancel or Stop it to start a new run.");
            assert_eq!(m.stage_label(), "Busy");
        })
        .step(I::Cancel, [E::CancelRun])
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Idle);
            assert!(m.can_start());
            assert!(!m.can_cancel());
        })
        // Stop ends the earlier run the same way.
        .step(
            I::StartConfirmed,
            [E::Validate {
                generation: 2,
                request: request(),
            }],
        )
        .step(
            I::Validated {
                generation: 2,
                outcome: V::Passed,
            },
            [E::Start {
                generation: 2,
                request: request(),
            }],
        )
        .step(
            I::StartFinished {
                generation: 2,
                result: Err(RunStartError::Busy),
            },
            [],
        )
        .step(I::Stop, [E::StopRun])
        .assert_state(|m| assert_eq!(m.stage(), S::Idle))
        // The slot is free: the next start runs.
        .step(
            I::StartConfirmed,
            [E::Validate {
                generation: 3,
                request: request(),
            }],
        )
        .step(
            I::Validated {
                generation: 3,
                outcome: V::Passed,
            },
            [E::Start {
                generation: 3,
                request: request(),
            }],
        )
        .step(started_intent(3, "run-3"), [])
        .assert_state(|m| assert_eq!(m.run_id(), Some("run-3")));
}

#[test]
fn start_errors_land_on_their_stage() {
    let _ = Script::new(filled())
        .step(
            I::StartConfirmed,
            [E::Validate {
                generation: 1,
                request: request(),
            }],
        )
        .step(
            I::Validated {
                generation: 1,
                outcome: V::Passed,
            },
            [E::Start {
                generation: 1,
                request: request(),
            }],
        )
        .step(
            I::StartFinished {
                generation: 1,
                result: Err(RunStartError::Validation(
                    RunValidationError::PrefixPathNotDirectory,
                )),
            },
            [],
        )
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Idle);
            assert_eq!(
                m.field_error(RunField::PrefixPath),
                Some("The prefix path must be a directory.")
            );
            assert!(!m.can_cancel());
        })
        .step(
            I::StartConfirmed,
            [E::Validate {
                generation: 2,
                request: request(),
            }],
        )
        .step(
            I::Validated {
                generation: 2,
                outcome: V::Passed,
            },
            [E::Start {
                generation: 2,
                request: request(),
            }],
        )
        .step(
            I::StartFinished {
                generation: 2,
                result: Err(RunStartError::Runtime(error(ServiceErrorKind::Io, "boom"))),
            },
            [],
        )
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Failed);
            assert_eq!(m.error(), Some("boom"));
            assert_eq!(m.run_id(), None);
            assert!(!m.can_cancel());
            assert!(!m.log_visible());
            assert!(m.can_start());
        })
        .step(
            I::StartConfirmed,
            [E::Validate {
                generation: 3,
                request: request(),
            }],
        )
        .step(
            I::Validated {
                generation: 3,
                outcome: V::Passed,
            },
            [E::Start {
                generation: 3,
                request: request(),
            }],
        )
        .step(
            I::StartFinished {
                generation: 3,
                result: Err(RunStartError::Cancelled),
            },
            [],
        )
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Cancelled);
            assert_eq!(m.error(), None);
            assert_eq!(m.status_text(), "Run cancelled.");
            assert!(m.can_start());
        });
}

#[test]
fn cancel_then_stop_escalate_and_the_run_ends_cancelled() {
    let _ = Script::new(running())
        .step(I::Cancel, [E::CancelRun])
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Cancelling);
            assert!(!m.can_cancel());
            assert!(m.can_stop());
            assert!(!m.can_start());
            assert_eq!(m.pipeline_phase(), LaunchPhase::Idle);
            assert_eq!(m.status_text(), "Cancelling...");
            assert_eq!(m.hint_text(), "Waiting for the executable to exit.");
            assert_eq!(m.action_label(), "Cancelling...");
            assert_eq!(m.stage_label(), "Cancelling");
        })
        .step(I::Cancel, [])
        .step(I::Stop, [E::StopRun])
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Stopping);
            assert!(!m.can_cancel());
            assert!(!m.can_stop());
            assert_eq!(m.hint_text(), "Waiting for the executable to be killed.");
            assert_eq!(m.action_label(), "Stopping...");
            assert_eq!(m.stage_label(), "Stopping");
        })
        .step(I::Stop, [])
        .step(
            I::Finished {
                run_id: RUN.to_owned(),
                completion: Some(RunCompletion {
                    code: None,
                    signal: Some(9),
                }),
            },
            [],
        )
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Cancelled);
            assert_eq!(m.error(), None, "an asked end is not a failure");
            assert_eq!(m.status_text(), "Run cancelled.");
            assert!(m.can_start());
            assert!(!m.log_visible(), "a silent ended run hides the log region");
        });
    // A cancel that ends with no completion at all is still the asked end.
    let mut model = running();
    let _ = model.reduce(I::Cancel);
    let _ = model.reduce(I::Finished {
        run_id: RUN.to_owned(),
        completion: None,
    });
    assert_eq!(model.stage(), S::Cancelled);
    assert_eq!(model.error(), None);
    // Cancel and Stop outside a run do nothing.
    let mut idle = filled();
    assert_eq!(idle.reduce(I::Cancel), vec![]);
    assert_eq!(idle.reduce(I::Stop), vec![]);
}

#[test]
fn cancel_during_validation_starts_nothing() {
    let _ = Script::new(filled())
        .step(
            I::StartConfirmed,
            [E::Validate {
                generation: 1,
                request: request(),
            }],
        )
        .step(I::Cancel, [E::CancelRun])
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Cancelling);
            assert!(m.is_running());
        })
        .step(
            I::Validated {
                generation: 1,
                outcome: V::Passed,
            },
            [],
        )
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Cancelled);
            assert_eq!(m.run_id(), None);
            assert!(m.can_start());
        });
}

#[test]
fn cancel_during_the_start_ends_the_run_once_its_stream_finishes() {
    let _ = Script::new(filled())
        .step(
            I::StartConfirmed,
            [E::Validate {
                generation: 1,
                request: request(),
            }],
        )
        .step(
            I::Validated {
                generation: 1,
                outcome: V::Passed,
            },
            [E::Start {
                generation: 1,
                request: request(),
            }],
        )
        .step(I::Cancel, [E::CancelRun])
        .step(started_intent(1, RUN), [])
        .assert_state(|m| {
            // The executable spawned before the cancel landed: the run is
            // tracked, and its own end finishes it.
            assert_eq!(m.stage(), S::Cancelling);
            assert_eq!(m.run_id(), Some(RUN));
            assert!(m.log_visible());
        })
        .step(
            I::Finished {
                run_id: RUN.to_owned(),
                completion: Some(RunCompletion {
                    code: None,
                    signal: Some(15),
                }),
            },
            [],
        )
        .assert_state(|m| assert_eq!(m.stage(), S::Cancelled));
}

#[test]
fn a_natural_exit_racing_cancel_keeps_its_actual_code() {
    for (code, stage) in [(0, S::Succeeded), (2, S::Failed)] {
        let mut model = running();
        let _ = model.reduce(I::Cancel);
        let _ = model.reduce(I::Finished {
            run_id: RUN.to_owned(),
            completion: Some(RunCompletion {
                code: Some(code),
                signal: None,
            }),
        });
        assert_eq!(model.stage(), stage);
        if code == 0 {
            assert_eq!(model.error(), None);
            assert!(
                !model.log_visible(),
                "a silent success shows no waiting log"
            );
        } else {
            assert_eq!(model.error(), Some("Run process exited with code 2."));
        }
    }
}

#[test]
fn deferred_form_callbacks_cannot_edit_or_browse_while_a_run_is_active() {
    let mut model = running();
    let before = model.form().clone();
    for intent in [
        I::SetField {
            field: RunField::ExecutablePath,
            value: "/late.exe".to_owned(),
        },
        I::Browse(RunField::ExecutablePath),
        I::PathPicked {
            request: 1,
            field: RunField::ExecutablePath,
            result: Ok(Some("/late.exe".to_owned())),
        },
        I::ReloadProtonInstalls,
    ] {
        assert_eq!(model.reduce(intent), vec![]);
        assert_eq!(model.form(), &before);
    }
}
