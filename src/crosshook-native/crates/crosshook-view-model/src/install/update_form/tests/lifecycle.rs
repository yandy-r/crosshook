//! The job: the start sequence, completions, every failure, cancel, stale
//! generations and reset.

use super::*;

/// (result message, log path, has output): what must stay visible after a
/// run ended.
fn visible(model: &UpdateGameModel) -> (Option<&str>, Option<&str>, bool) {
    (
        model.result().map(|r| r.message.as_str()),
        model.helper_log_path(),
        model.has_output(),
    )
}

#[test]
fn the_happy_path_validates_starts_and_completes() {
    let model = ready();
    let expected = model.form().clone();
    Script::new(model)
        .step(I::StartPressed, [E::ConfirmStart])
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Idle, "the confirmation starts nothing");
        })
        .step(I::StartConfirmed, [validate(1, &expected)])
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Preparing);
            assert!(m.is_running());
            assert!(!m.form_editable());
            assert_eq!(m.action_label(), "Validating...");
            assert_eq!(m.status_text(), "Validating...");
            assert_eq!(m.hint_text(), "");
            assert!(m.log_visible());
        })
        .step(
            I::Validated {
                generation: 1,
                outcome: V::Passed,
            },
            [start(1, &expected)],
        )
        .step(
            I::StartFinished {
                generation: 1,
                result: started(RUN),
            },
            [],
        )
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Running);
            assert_eq!(m.run_id(), Some(RUN));
            assert_eq!(m.helper_log_path(), Some(LOG));
            assert_eq!(m.result().map(|r| r.message.as_str()), Some(LAUNCHED));
            assert!(!m.has_output());
            assert!(m.can_cancel());
            assert!(!m.can_start());
            assert_eq!(m.action_label(), "Running...");
            assert_eq!(m.status_text(), "Running update...");
            assert_eq!(m.hint_text(), "Check the console for live output.");
            assert_eq!(m.stage_label(), "Running updater");
        })
        .step(
            I::Output {
                run_id: RUN.to_owned(),
            },
            [],
        )
        .assert_state(|m| assert!(m.has_output()))
        .step(finished(RUN, done(Some(0), None)), [])
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Complete);
            assert_eq!(m.stage_label(), "Complete");
            assert_eq!(m.status_text(), LAUNCHED);
            assert_eq!(m.hint_text(), "The update was applied successfully.");
            assert_eq!(m.action_label(), "Apply Update");
            assert_eq!(m.error(), None);
            assert_eq!(m.helper_log_path(), Some(LOG));
            assert!(m.has_output());
            assert!(m.log_visible());
            assert!(!m.can_cancel());
            assert!(m.can_start());
            assert!(m.form_editable());
        })
        .into_inner();
}

#[test]
fn a_default_completion_message_falls_back_to_update_complete() {
    let mut model = ready();
    let _ = model.reduce(I::StartConfirmed);
    let _ = model.reduce(I::Validated {
        generation: 1,
        outcome: V::Passed,
    });
    let _ = model.reduce(I::StartFinished {
        generation: 1,
        result: Ok(UpdateResult {
            succeeded: true,
            message: String::new(),
            helper_log_path: LOG.to_owned(),
            run_id: RUN.to_owned(),
        }),
    });
    assert!(model.reduce(finished(RUN, done(Some(0), None))).is_empty());
    assert_eq!(model.stage(), S::Complete);
    assert_eq!(model.status_text(), "Update complete.");
}

#[test]
fn completions_carry_the_code_the_signal_or_no_status() {
    let cases: [(Option<i32>, Option<i32>, &str); 3] = [
        (Some(3), None, "Update process exited with code 3."),
        (None, Some(15), "Update process was terminated by a signal."),
        (None, None, NO_COMPLETION),
    ];
    for (code, signal, expected) in cases {
        let mut model = running();
        let _ = model.reduce(I::Output {
            run_id: RUN.to_owned(),
        });
        assert!(model.reduce(finished(RUN, done(code, signal))).is_empty());
        assert_eq!(model.stage(), S::Failed, "{expected}");
        assert_eq!(model.error(), Some(expected), "{expected}");
        assert_eq!(model.status_text(), expected);
        assert_eq!(model.hint_text(), "Check the console log for details.");
        assert_eq!(model.action_label(), "Apply Update");
        assert_eq!(model.stage_label(), "Failed");
        // The start's message, log path and the output stay visible.
        assert_eq!(visible(&model), (Some(LAUNCHED), Some(LOG), true));
        assert!(!model.can_cancel());
        assert!(model.can_start());
    }
    // A run that ended without any completion.
    let mut model = running();
    assert!(model.reduce(finished(RUN, None)).is_empty());
    assert_eq!(model.stage(), S::Failed);
    assert_eq!(model.error(), Some(NO_COMPLETION));
    // A failure without output shows no log region.
    assert!(!model.log_visible());
}

#[test]
fn a_failed_validation_shows_a_field_or_the_general_error() {
    let mut model = ready();
    let _ = model.reduce(I::StartConfirmed);
    assert!(model
        .reduce(I::Validated {
            generation: 1,
            outcome: V::Invalid(UpdateValidationError::UpdaterPathNotWindowsExecutable),
        })
        .is_empty());
    assert_eq!(model.stage(), S::Idle);
    assert_eq!(
        model.field_error(UpdateField::UpdaterPath),
        Some("The updater executable path must point to a Windows .exe file.")
    );
    assert_eq!(model.status_text(), "");
    assert!(model.can_start());

    let _ = model.reduce(I::StartConfirmed);
    assert!(model
        .reduce(I::Validated {
            generation: 2,
            outcome: V::Failed(error(ServiceErrorKind::Internal, "boom")),
        })
        .is_empty());
    assert_eq!(model.stage(), S::Idle);
    assert_eq!(model.general_error(), Some("boom"));
    assert_eq!(model.field_error(UpdateField::UpdaterPath), None);

    let _ = model.reduce(I::StartConfirmed);
    assert!(model
        .reduce(I::Validated {
            generation: 3,
            outcome: V::Failed(ServiceError::validation(
                "prefix_path",
                "The prefix path must be a directory."
            )),
        })
        .is_empty());
    assert_eq!(
        model.field_error(UpdateField::PrefixPath),
        Some("The prefix path must be a directory.")
    );
    assert_eq!(model.general_error(), None);
}

#[test]
fn start_errors_distinguish_field_busy_cancelled_and_runtime() {
    let mut model = starting();
    let file = ServiceError::validation("updater_path", "odd text");
    assert!(model
        .reduce(I::StartFinished {
            generation: 1,
            result: Err(StartError::Field(file.clone())),
        })
        .is_empty());
    assert_eq!(model.stage(), S::Idle);
    assert_eq!(
        model.field_error(UpdateField::UpdaterPath),
        Some("odd text")
    );

    let mut model = starting();
    let _ = model.reduce(I::StartFinished {
        generation: 1,
        result: Err(StartError::Validation(
            UpdateValidationError::ProtonPathMissing,
        )),
    });
    assert_eq!(model.stage(), S::Idle);
    assert_eq!(
        model.field_error(UpdateField::ProtonPath),
        Some("The Proton path does not exist.")
    );

    let mut model = starting();
    let _ = model.reduce(I::StartFinished {
        generation: 1,
        result: Err(StartError::Busy),
    });
    assert_eq!(model.stage(), S::Busy);
    assert!(model.can_cancel());
    assert!(!model.can_start());
    assert_eq!(
        model.status_text(),
        "An update started earlier in this window is still active."
    );
    assert_eq!(model.hint_text(), "Cancel it to start a new update.");
    assert_eq!(model.stage_label(), "Busy");
    assert_eq!(model.reduce(I::Cancel), vec![E::CancelRun]);
    assert_eq!(model.stage(), S::Idle);

    let mut model = starting();
    let _ = model.reduce(I::StartFinished {
        generation: 1,
        result: Err(StartError::Cancelled),
    });
    assert_eq!(model.stage(), S::Cancelled);
    assert_eq!(model.error(), None);
    assert_eq!(model.status_text(), "Update cancelled.");
    assert!(model.can_start());

    let mut model = starting();
    let runtime = error(
        ServiceErrorKind::Conflict,
        "another operation is already running for this prefix",
    );
    let _ = model.reduce(I::StartFinished {
        generation: 1,
        result: Err(StartError::Runtime(runtime.clone())),
    });
    assert_eq!(model.stage(), S::Failed);
    assert_eq!(model.error(), Some(runtime.message.as_str()));
    assert_eq!(model.status_text(), runtime.message);
    assert_eq!(model.result(), None);
    assert_eq!(model.helper_log_path(), None);
    assert_eq!(model.action_label(), "Apply Update");
}

#[test]
fn cancel_during_the_run_ends_cancelled() {
    let mut model = running();
    assert_eq!(model.reduce(I::Cancel), vec![E::CancelRun]);
    assert_eq!(model.stage(), S::Cancelling);
    assert!(model.is_running());
    assert!(!model.can_cancel());
    assert!(model.reduce(I::Cancel).is_empty());
    assert!(!model.form_editable());
    assert_eq!(model.action_label(), "Cancelling...");
    assert_eq!(model.status_text(), "Cancelling...");
    assert_eq!(model.hint_text(), "Waiting for the updater to exit.");
    assert!(model.reduce(finished(RUN, done(None, Some(15)))).is_empty());
    assert_eq!(model.stage(), S::Cancelled);
    assert_eq!(model.error(), None);
    assert_eq!(
        model.hint_text(),
        "Review the output below and the run log for details."
    );
    assert!(model.can_start());

    // A natural exit racing Cancel keeps its code.
    let mut model = running();
    let _ = model.reduce(I::Cancel);
    assert!(model.reduce(finished(RUN, done(Some(0), None))).is_empty());
    assert_eq!(model.stage(), S::Complete);
    let mut model = running();
    let _ = model.reduce(I::Cancel);
    assert!(model.reduce(finished(RUN, done(Some(1), None))).is_empty());
    assert_eq!(model.stage(), S::Failed);
    assert_eq!(model.error(), Some("Update process exited with code 1."));
    // No completion at all after Cancel is a cancelled run.
    let mut model = running();
    let _ = model.reduce(I::Cancel);
    assert!(model.reduce(finished(RUN, None)).is_empty());
    assert_eq!(model.stage(), S::Cancelled);
}

#[test]
fn cancel_while_preventing_the_start() {
    // While validating: nothing starts.
    let mut model = ready();
    let _ = model.reduce(I::StartConfirmed);
    assert_eq!(model.reduce(I::Cancel), vec![E::CancelRun]);
    assert_eq!(model.stage(), S::Cancelling);
    assert!(model
        .reduce(I::Validated {
            generation: 1,
            outcome: V::Passed,
        })
        .is_empty());
    assert_eq!(model.stage(), S::Cancelled);
    assert_eq!(model.run_id(), None);
    assert_eq!(
        model.reduce(I::StartConfirmed).len(),
        1,
        "a new generation starts"
    );

    // While starting: the run is tracked and its own end finishes it.
    let mut model = starting();
    assert_eq!(model.reduce(I::Cancel), vec![E::CancelRun]);
    assert!(model
        .reduce(I::StartFinished {
            generation: 1,
            result: started(RUN),
        })
        .is_empty());
    assert_eq!(model.stage(), S::Cancelling);
    assert_eq!(model.run_id(), Some(RUN));
    assert!(model.reduce(finished(RUN, done(None, Some(15)))).is_empty());
    assert_eq!(model.stage(), S::Cancelled);
}

#[test]
fn stale_generations_and_foreign_runs_are_ignored() {
    let mut model = ready();
    let _ = model.reduce(I::StartConfirmed);
    assert!(model
        .reduce(I::Validated {
            generation: 9,
            outcome: V::Passed,
        })
        .is_empty());
    assert_eq!(model.stage(), S::Preparing);
    let _ = model.reduce(I::Validated {
        generation: 1,
        outcome: V::Passed,
    });
    assert!(model
        .reduce(I::StartFinished {
            generation: 9,
            result: started(RUN),
        })
        .is_empty());
    assert_eq!(model.run_id(), None);

    let mut model = running();
    assert!(model
        .reduce(I::Output {
            run_id: "other".to_owned(),
        })
        .is_empty());
    assert!(!model.has_output());
    assert!(model
        .reduce(finished("other", done(Some(0), None)))
        .is_empty());
    assert_eq!(model.stage(), S::Running);
}

#[test]
fn reset_cancels_a_run_and_clears_the_form_but_keeps_the_list() {
    let mut model = running();
    let _ = model.reduce(I::Output {
        run_id: RUN.to_owned(),
    });
    assert_eq!(model.reduce(I::Reset), vec![E::CancelRun]);
    assert_eq!(model.stage(), S::Idle);
    assert_eq!(model.form(), &UpdateGameForm::default());
    assert_eq!(model.selected_profile(), "");
    assert_eq!(model.cover_source(), None);
    assert_eq!(model.loading_profile(), None);
    assert_eq!(model.run_id(), None);
    assert_eq!(model.result(), None);
    assert_eq!(model.error(), None);
    assert!(!model.has_output());
    assert!(!model.log_visible());
    assert_eq!(model.profiles_error(), None);
    assert_eq!(
        model.profiles(),
        ["alpha", "beta"].map(String::from).as_slice()
    );
    // Reset while idle cancels nothing.
    assert!(model.reduce(I::Reset).is_empty());
}

#[test]
fn a_start_that_finished_after_reset_is_detached_and_cancelled() {
    let mut model = starting();
    assert_eq!(model.reduce(I::Reset), vec![E::CancelRun]);
    assert_eq!(
        model.reduce(I::StartFinished {
            generation: 1,
            result: started(RUN),
        }),
        vec![E::CancelRun]
    );
    assert_eq!(model.run_id(), None);
    assert_eq!(model.stage(), S::Idle);
    assert!(model.reduce(finished(RUN, done(Some(0), None))).is_empty());
    assert_eq!(model.stage(), S::Idle);
}

#[test]
fn the_form_is_frozen_while_an_update_is_in_flight() {
    let mut model = running();
    assert!(model
        .reduce(set(UpdateField::UpdaterPath, "/other.exe"))
        .is_empty());
    assert_eq!(model.field_text(UpdateField::UpdaterPath), UPDATER);
    assert!(model.reduce(I::Browse(UpdateField::UpdaterPath)).is_empty());
    assert!(model
        .reduce(I::SelectProfile {
            name: "beta".to_owned(),
        })
        .is_empty());
    assert_eq!(model.selected_profile(), "alpha");
}
