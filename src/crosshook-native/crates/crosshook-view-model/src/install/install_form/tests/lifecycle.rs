//! The job: the gate, the start sequence, and every way a start or an
//! install can fail. Cancel, reset and the frozen form are in `run_control`.

use super::*;

#[test]
fn a_new_model_is_an_empty_proton_run_form_that_cannot_start() {
    let model = InstallGameModel::new();
    assert_eq!(model.form(), &InstallGameForm::default());
    assert_eq!(model.form().runner_method, "proton_run");
    assert_eq!(model.stage(), S::Idle);
    assert!(!model.can_start());
    assert!(!model.can_cancel());
    assert!(!model.is_running());
    assert!(model.form_editable());
    assert_eq!(
        model.required_fields().first_missing_id(),
        Some("profile-name")
    );
    assert_eq!(
        model.required_fields().hint(),
        "Complete required fields (first missing: Profile name)."
    );
    assert_eq!(model.default_prefix_state(), DefaultPrefixState::Idle);
    assert_eq!(model.prefix_state_label(), "Awaiting profile name");
    assert_eq!(model.action_label(), "Install Game");
    assert_eq!(model.stage_label(), "Idle");
    assert_eq!(
        model.status_text(),
        "Fill the install form to resolve a default prefix and launch the installer."
    );
    assert_eq!(
        model.hint_text(),
        "As you type the profile name, CrossHook will resolve a default prefix under your local data directory."
    );
    assert_eq!(model.result(), None);
    assert_eq!(model.helper_log_path(), None);
    assert_eq!(model.run_id(), None);
    assert_eq!(model.error(), None);
    assert!(!model.log_visible());
    assert!(!model.can_review());
    assert_eq!(model.review_payload(), None);
    assert_eq!(
        model.actions_guidance(),
        "The generated profile stays editable until the modal save step."
    );
    assert_eq!(
        model.candidate_hint(),
        "Run the installer to discover candidate executables."
    );
}

#[test]
fn install_requires_the_gate_and_no_pending_prefix() {
    let mut model = InstallGameModel::new();
    assert!(model.reduce(I::InstallPressed).is_empty());
    assert!(model.reduce(I::StartConfirmed).is_empty());

    let request = fill_required(&mut model);
    // The gate still lacks the prefix, and a default prefix is being resolved.
    assert_eq!(
        model.required_fields().first_missing_id(),
        Some("runtime-prefix-path")
    );
    assert!(model.is_resolving_default_prefix());
    assert!(!model.can_start());

    // A typed prefix satisfies the gate, but the pending resolution still
    // blocks the button (Classic `isResolvingDefaultPrefixPath`).
    assert!(model
        .reduce(set(InstallField::PrefixPath, "/typed"))
        .is_empty());
    assert!(model.required_fields().is_ready());
    assert!(!model.can_start());
    assert!(model.reduce(I::InstallPressed).is_empty());

    // The answer never overwrites the typed prefix, and unblocks the button.
    assert!(model
        .reduce(I::DefaultPrefixResolved {
            request,
            result: Ok(PREFIX.to_owned()),
        })
        .is_empty());
    assert_eq!(model.field_text(InstallField::PrefixPath), "/typed");
    assert!(model.can_start());
    assert_eq!(model.reduce(I::InstallPressed), vec![E::ConfirmStart]);
    // The confirmation itself starts nothing.
    assert_eq!(model.stage(), S::Idle);
}

#[test]
fn the_happy_path_resolves_validates_starts_and_opens_the_review() {
    let mut model = filled();
    // A fresh prefix: the model must resolve it first.
    model.form.prefix_path.clear();
    let mut expected = model.form().clone();
    expected.prefix_path = PREFIX.to_owned();
    Script::new(model)
        .step(I::StartConfirmed, [E::ResolveDefaultPrefix {
            request: 2,
            profile_name: NAME.to_owned(),
        }])
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Preparing);
            assert!(m.is_running());
            assert!(!m.form_editable());
            assert_eq!(m.action_label(), "Install Game");
            assert_eq!(
                m.status_text(),
                "Resolving the default prefix path from the current profile name."
            );
        })
        .step(
            I::DefaultPrefixResolved {
                request: 2,
                result: Ok(PREFIX.to_owned()),
            },
            [validate(1, &expected)],
        )
        .assert_state(|m| {
            assert_eq!(m.field_text(InstallField::PrefixPath), PREFIX);
            assert_eq!(m.stage(), S::Preparing);
            assert_eq!(
                m.status_text(),
                "Validating install inputs and preparing to launch the installer."
            );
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
            assert_eq!(m.helper_log_path(), None, "the log path arrives with the result");
            assert!(m.log_visible());
            assert!(!m.has_output());
            assert!(m.can_cancel());
            assert_eq!(m.action_label(), "Installing...");
            assert_eq!(m.stage_label(), "Running installer");
            assert_eq!(m.status_text(), "Installer execution is in progress through Proton.");
            assert_eq!(m.candidate_hint(), "Candidate discovery will appear after the installer exits.");
        })
        .step(I::Output { run_id: RUN.to_owned() }, [])
        .assert_state(|m| assert!(m.has_output()))
        .step(finished(RUN, Some(Ok(result(&CANDIDATES)))), [E::OpenReview {
            source: InstallReviewSource::InstallComplete,
            payload: InstallReviewPayload {
                profile_name: NAME.to_owned(),
                candidates: crate::install::review::candidates_from_paths(
                    &CANDIDATES.iter().map(|c| (*c).to_owned()).collect::<Vec<_>>(),
                ),
                helper_log_path: LOG.to_owned(),
                message: "Installer completed. Review the generated profile.".to_owned(),
            },
        }])
        .assert_state(|m| {
            assert_eq!(m.stage(), S::ReviewRequired);
            assert_eq!(m.stage_label(), "Review required");
            assert_eq!(m.action_label(), "Retry Install");
            assert_eq!(m.helper_log_path(), Some(LOG));
            assert_eq!(m.result().map(|r| r.succeeded), Some(true));
            assert!(m.can_review());
            assert!(m.can_start());
            assert!(!m.can_cancel());
            assert!(m.log_visible(), "the output stays after the install");
            assert_eq!(
                m.status_text(),
                "Installer finished. Confirm the final executable before the profile can be handed off."
            );
        })
        .into_inner();
}

#[test]
fn a_set_prefix_skips_the_resolution() {
    let mut model = filled();
    assert_eq!(
        model.reduce(I::StartConfirmed),
        vec![validate(1, model.form())]
    );
}

#[test]
fn a_validation_rejection_shows_the_field_error_and_returns_to_idle() {
    let mut model = filled();
    let _ = model.reduce(I::StartConfirmed);
    assert!(model
        .reduce(I::Validated {
            generation: 1,
            outcome: V::Invalid(InstallValidationError::InstallerPathNotWindowsExecutable),
        })
        .is_empty());
    assert_eq!(model.stage(), S::Idle);
    assert_eq!(
        model.field_error(InstallField::InstallerPath),
        Some("The installer path must point to a Windows .exe file.")
    );
    assert_eq!(model.general_error(), None);
    assert_eq!(model.error(), None);
    assert_eq!(model.action_label(), "Install Game");
    assert!(model.form_editable());
    assert!(
        model.can_start(),
        "the form still holds every required input"
    );
}

#[test]
fn a_failed_validation_shows_the_general_error() {
    let mut model = filled();
    let _ = model.reduce(I::StartConfirmed);
    assert!(model
        .reduce(I::Validated {
            generation: 1,
            outcome: V::Failed(error(ServiceErrorKind::Unavailable, "offline")),
        })
        .is_empty());
    assert_eq!(model.stage(), S::Idle);
    assert_eq!(model.general_error(), Some("offline"));
    // A structured field error from the validator lands on its field.
    let _ = model.reduce(I::StartConfirmed);
    assert!(model
        .reduce(I::Validated {
            generation: 2,
            outcome: V::Failed(ServiceError::validation(
                "proton_path",
                "A Proton path is required."
            )),
        })
        .is_empty());
    assert_eq!(
        model.field_error(InstallField::ProtonPath),
        Some("A Proton path is required.")
    );
    assert_eq!(model.general_error(), None);
}

#[test]
fn start_errors_distinguish_field_busy_cancelled_and_runtime() {
    let mut model = filled();
    // A structured field error (a prefix path that exists as a file).
    let _ = model.reduce(I::StartConfirmed);
    let _ = model.reduce(I::Validated {
        generation: 1,
        outcome: V::Passed,
    });
    let file = ServiceError::validation(
        "prefix_path",
        "The selected prefix path '/p' already exists as a file. Choose a directory path instead.",
    );
    assert!(model
        .reduce(I::StartFinished {
            generation: 1,
            result: Err(StartError::Field(file.clone())),
        })
        .is_empty());
    assert_eq!(model.stage(), S::Idle);
    assert_eq!(
        model.field_error(InstallField::PrefixPath),
        Some(file.message.as_str())
    );
    assert_eq!(model.error(), None);

    // The window's earlier install still holds the slot.
    let _ = model.reduce(I::StartConfirmed);
    let _ = model.reduce(I::Validated {
        generation: 2,
        outcome: V::Passed,
    });
    assert!(model
        .reduce(I::StartFinished {
            generation: 2,
            result: Err(StartError::Busy),
        })
        .is_empty());
    assert_eq!(model.stage(), S::Busy);
    assert!(model.can_cancel());
    assert!(!model.can_start());
    assert_eq!(
        model.status_text(),
        "An install started earlier in this window is still active."
    );
    assert_eq!(model.hint_text(), "Cancel it to start a new install.");
    assert_eq!(model.stage_label(), "Busy");

    // Cancelled before the installer spawned.
    let _ = model.reduce(I::Cancel);
    let _ = model.reduce(I::StartConfirmed);
    let _ = model.reduce(I::Validated {
        generation: 3,
        outcome: V::Passed,
    });
    assert!(model
        .reduce(I::StartFinished {
            generation: 3,
            result: Err(StartError::Cancelled),
        })
        .is_empty());
    assert_eq!(model.stage(), S::Cancelled);
    assert_eq!(model.error(), None);
    assert_eq!(model.status_text(), "Install cancelled.");
    assert!(model.can_start());

    // Any other failure keeps the stage and the error.
    let _ = model.reduce(I::StartConfirmed);
    let _ = model.reduce(I::Validated {
        generation: 4,
        outcome: V::Passed,
    });
    let runtime = error(
        ServiceErrorKind::Conflict,
        "another operation is already running for this prefix",
    );
    assert!(model
        .reduce(I::StartFinished {
            generation: 4,
            result: Err(StartError::Runtime(runtime.clone())),
        })
        .is_empty());
    assert_eq!(model.stage(), S::Failed);
    assert_eq!(model.error(), Some(runtime.message.as_str()));
    assert_eq!(model.status_text(), runtime.message);
    assert_eq!(
        model.hint_text(),
        "The install request failed. Review the error message and adjust the inputs before retrying."
    );
    assert_eq!(model.action_label(), "Retry Install");
    assert_eq!(model.helper_log_path(), None);
    assert!(!model.log_visible(), "nothing produced output yet");
}

#[test]
fn a_start_error_with_the_validation_text_is_a_validation_error() {
    let mut model = filled();
    let _ = model.reduce(I::StartConfirmed);
    let _ = model.reduce(I::Validated {
        generation: 1,
        outcome: V::Passed,
    });
    assert!(model
        .reduce(I::StartFinished {
            generation: 1,
            result: Err(StartError::Validation(
                InstallValidationError::ProtonPathMissing
            )),
        })
        .is_empty());
    assert_eq!(model.stage(), S::Idle);
    assert_eq!(
        model.field_error(InstallField::ProtonPath),
        Some("The Proton path does not exist.")
    );
}

#[test]
fn a_failed_install_keeps_the_stage_the_log_path_and_the_output() {
    let mut model = running();
    assert!(model
        .reduce(I::Output {
            run_id: RUN.to_owned()
        })
        .is_empty());
    let failure = error(
        ServiceErrorKind::Io,
        "The installer exited unsuccessfully with status code 1. Review the log file for details.",
    );
    assert!(model
        .reduce(finished(RUN, Some(Err(failure.clone()))))
        .is_empty());
    assert_eq!(model.stage(), S::Failed);
    assert_eq!(model.error(), Some(failure.message.as_str()));
    assert_eq!(model.status_text(), failure.message);
    assert_eq!(model.result(), None);
    assert_eq!(model.helper_log_path(), None);
    assert!(model.has_output());
    assert!(model.log_visible());
    assert_eq!(model.run_id(), Some(RUN));
    assert!(!model.can_review());
    assert_eq!(model.action_label(), "Retry Install");
    assert_eq!(model.stage_label(), "Failed");
}

#[test]
fn a_result_that_did_not_succeed_is_failed_without_a_review() {
    let mut model = running();
    let mut failed = result(&CANDIDATES);
    failed.succeeded = false;
    failed.message = "Installer failed.".to_owned();
    assert!(model
        .reduce(finished(RUN, Some(Ok(failed.clone()))))
        .is_empty());
    assert_eq!(model.stage(), S::Failed);
    assert_eq!(model.error(), Some("Installer failed."));
    assert_eq!(model.result(), Some(&failed));
    assert_eq!(model.helper_log_path(), Some(LOG));
    assert!(!model.can_review());
    assert!(model.reduce(I::OpenReviewPressed).is_empty());
}

#[test]
fn a_run_without_a_completion_is_failed() {
    let mut model = running();
    assert!(model.reduce(finished(RUN, None)).is_empty());
    assert_eq!(model.stage(), S::Failed);
    assert_eq!(model.error(), Some(NO_COMPLETION));
}

#[test]
fn a_cancelled_run_we_did_not_ask_for_is_failed_with_its_text() {
    let mut model = running();
    let cancelled = error(ServiceErrorKind::Cancelled, "The installer was cancelled.");
    assert!(model.reduce(finished(RUN, Some(Err(cancelled)))).is_empty());
    assert_eq!(model.stage(), S::Failed);
    assert_eq!(model.error(), Some("The installer was cancelled."));
}
