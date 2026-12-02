//! Cancel at every step, the natural exit that races it, stale generations,
//! reset, a start that lands after its reset, the frozen form and edits.

use super::*;

/// `filled()`, confirmed and validated (the start is pending).
fn starting() -> InstallGameModel {
    let mut model = filled();
    let _ = model.reduce(I::StartConfirmed);
    let _ = model.reduce(I::Validated {
        generation: 1,
        outcome: V::Passed,
    });
    model
}
#[test]
fn cancel_during_the_run_ends_cancelled() {
    let mut model = running();
    assert_eq!(model.reduce(I::Cancel), vec![E::CancelRun]);
    assert_eq!(model.stage(), S::Cancelling);
    assert!(model.is_running());
    assert!(!model.can_cancel(), "a repeated Cancel is a no-op");
    assert!(model.reduce(I::Cancel).is_empty());
    assert!(!model.form_editable());
    assert!(!model.can_start());
    assert_eq!(model.action_label(), "Cancelling...");
    assert_eq!(model.status_text(), "Cancelling the installer...");
    assert_eq!(model.hint_text(), "Waiting for the installer to exit.");

    let cancelled = error(ServiceErrorKind::Cancelled, "The installer was cancelled.");
    assert!(model.reduce(finished(RUN, Some(Err(cancelled)))).is_empty());
    assert_eq!(model.stage(), S::Cancelled);
    assert_eq!(model.error(), None);
    assert_eq!(model.status_text(), "Install cancelled.");
    assert_eq!(model.action_label(), "Install Game");
    assert!(model.can_start());
    assert!(model.form_editable());
    // The same when the job ended without reporting.
    let mut model = running();
    let _ = model.reduce(I::Cancel);
    assert!(model.reduce(finished(RUN, None)).is_empty());
    assert_eq!(model.stage(), S::Cancelled);
}

#[test]
fn a_natural_result_racing_cancel_is_kept() {
    let mut model = running();
    let _ = model.reduce(I::Cancel);
    assert_eq!(
        model
            .reduce(finished(RUN, Some(Ok(result(&CANDIDATES)))))
            .len(),
        1
    );
    assert_eq!(model.stage(), S::ReviewRequired);
    // A failure that was not the cancel (a non-zero exit) stays a failure.
    let mut model = running();
    let _ = model.reduce(I::Cancel);
    let failure = error(ServiceErrorKind::Io, "exited with status code 1");
    assert!(model.reduce(finished(RUN, Some(Err(failure)))).is_empty());
    assert_eq!(model.stage(), S::Failed);
    assert_eq!(model.error(), Some("exited with status code 1"));
}

#[test]
fn cancel_while_validating_prevents_the_start() {
    let mut model = filled();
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
    // The next start is a new generation.
    assert_eq!(
        model.reduce(I::StartConfirmed),
        vec![validate(2, model.form())]
    );
}

#[test]
fn cancel_while_starting_prevents_tracking_the_run() {
    let mut model = starting();
    assert_eq!(model.reduce(I::Cancel), vec![E::CancelRun]);
    assert!(model
        .reduce(I::StartFinished {
            generation: 1,
            result: started(RUN),
        })
        .is_empty());
    assert_eq!(model.stage(), S::Cancelling);
    assert_eq!(model.run_id(), Some(RUN), "the run's own end finishes it");
    let cancelled = error(ServiceErrorKind::Cancelled, "The installer was cancelled.");
    assert!(model.reduce(finished(RUN, Some(Err(cancelled)))).is_empty());
    assert_eq!(model.stage(), S::Cancelled);
}

#[test]
fn cancel_ends_a_busy_slot() {
    let mut model = starting();
    let _ = model.reduce(I::StartFinished {
        generation: 1,
        result: Err(StartError::Busy),
    });
    assert_eq!(model.reduce(I::Cancel), vec![E::CancelRun]);
    assert_eq!(model.stage(), S::Idle);
    assert!(model.can_start());
}

#[test]
fn stale_generations_and_foreign_runs_are_ignored() {
    let mut model = filled();
    let _ = model.reduce(I::StartConfirmed);
    assert!(model
        .reduce(I::Validated {
            generation: 7,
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
            generation: 2,
            result: started(RUN),
        })
        .is_empty());
    assert_eq!(model.run_id(), None);
    assert_eq!(model.stage(), S::Preparing);

    let mut model = running();
    assert!(model
        .reduce(I::Output {
            run_id: "other".to_owned(),
        })
        .is_empty());
    assert!(!model.has_output());
    assert!(model
        .reduce(finished(
            "other",
            Some(Err(error(ServiceErrorKind::Io, "x")))
        ))
        .is_empty());
    assert_eq!(model.stage(), S::Running);
    assert!(model
        .reduce(I::Output {
            run_id: "other".to_owned(),
        })
        .is_empty());
    assert!(!model.has_output());
}

#[test]
fn reset_after_an_install_clears_everything() {
    let mut model = reviewed();
    let _ = model.reduce(I::Output {
        run_id: RUN.to_owned(),
    });
    let _ = model.reduce(I::SetField {
        field: InstallField::InstallerPath,
        value: String::new(),
    });
    // Nothing is in flight, so nothing is cancelled.
    assert!(model.reduce(I::Reset).is_empty());
    assert_eq!(model.stage(), S::Idle);
    assert_eq!(model.form(), &InstallGameForm::default());
    assert_eq!(model.run_id(), None);
    assert_eq!(model.result(), None);
    assert_eq!(model.error(), None);
    assert!(!model.has_output());
    assert!(!model.log_visible());
    assert_eq!(model.default_prefix_state(), DefaultPrefixState::Idle);
    assert_eq!(model.default_prefix_path(), "");
    assert!(!model.can_review());
    assert_eq!(model.review().candidates(), &[]);
    assert_eq!(model.review().executable_path(), "");
    assert_eq!(model.field_error(InstallField::InstallerPath), None);
    assert_eq!(model.field_text(InstallField::InstallerPath), "");
    assert_eq!(
        model.required_fields().hint(),
        "Complete required fields (first missing: Profile name)."
    );

    // Reset while running cancels; while idle it does not.
    let mut model = InstallGameModel::new();
    assert!(model.reduce(I::Reset).is_empty());
}

#[test]
fn a_start_that_finished_after_reset_is_detached_and_cancelled() {
    let mut model = starting();
    assert_eq!(model.reduce(I::Reset), vec![E::CancelRun]);
    // The start lands after the reset: the run is cancelled, not tracked.
    assert_eq!(
        model.reduce(I::StartFinished {
            generation: 1,
            result: started(RUN),
        }),
        vec![E::CancelRun]
    );
    assert_eq!(model.run_id(), None);
    assert_eq!(model.stage(), S::Idle);
    // Its events never apply.
    assert!(model
        .reduce(finished(RUN, Some(Ok(result(&CANDIDATES)))))
        .is_empty());
    assert_eq!(model.stage(), S::Idle);
}

#[test]
fn an_old_start_landing_during_a_newer_start_leaves_the_slot_to_it() {
    let mut model = starting();
    assert_eq!(model.reduce(I::Reset), vec![E::CancelRun]);
    // Refill the form and start again. The profile name asks for a
    // suggestion; answering it unblocks the button and leaves the typed
    // prefix alone.
    let request = prefix_request(&model.reduce(set(InstallField::ProfileName, NAME)));
    for intent in [
        set(InstallField::DisplayName, GAME),
        set(InstallField::InstallerPath, INSTALLER),
        set(InstallField::ProtonPath, PROTON),
        set(InstallField::PrefixPath, "/typed"),
    ] {
        assert!(model.reduce(intent).is_empty());
    }
    assert!(model
        .reduce(I::DefaultPrefixResolved {
            request,
            result: Ok("/suggested".to_owned()),
        })
        .is_empty());
    assert_eq!(model.field_text(InstallField::PrefixPath), "/typed");
    assert!(model.can_start());
    // Reset bumped the generation too (1 → 2), so this start is 3.
    assert_eq!(
        model.reduce(I::StartConfirmed),
        vec![validate(3, model.form())]
    );
    // The old start lands while the new one is still being validated: the
    // window's slot may belong to the new run, so nothing is cancelled.
    assert!(model
        .reduce(I::StartFinished {
            generation: 1,
            result: started(RUN),
        })
        .is_empty());
    assert_eq!(model.stage(), S::Preparing);
    assert_eq!(model.run_id(), None);
    // The new run proceeds and is the one tracked.
    let _ = model.reduce(I::Validated {
        generation: 3,
        outcome: V::Passed,
    });
    let _ = model.reduce(I::StartFinished {
        generation: 3,
        result: started("install-2"),
    });
    assert_eq!(model.run_id(), Some("install-2"));
    // The old run's events never apply.
    assert!(model
        .reduce(finished(RUN, Some(Ok(result(&CANDIDATES)))))
        .is_empty());
    assert_eq!(model.stage(), S::Running);
}

#[test]
fn the_form_is_frozen_while_an_install_is_in_flight() {
    let mut model = running();
    assert!(model
        .reduce(set(InstallField::InstallerPath, "/other.exe"))
        .is_empty());
    assert_eq!(model.field_text(InstallField::InstallerPath), INSTALLER);
    assert!(model
        .reduce(I::Browse(InstallField::InstallerPath))
        .is_empty());
    assert!(model.reduce(I::SelectCandidate { index: 0 }).is_empty());
}

#[test]
fn edits_clear_their_own_field_error_only() {
    let mut model = filled();
    let _ = model.reduce(I::StartConfirmed);
    let _ = model.reduce(I::Validated {
        generation: 1,
        outcome: V::Invalid(InstallValidationError::InstallerPathMissing),
    });
    assert!(model.field_error(InstallField::InstallerPath).is_some());
    assert!(model
        .reduce(set(InstallField::ProtonPath, "/other-proton"))
        .is_empty());
    assert!(model.field_error(InstallField::InstallerPath).is_some());
    assert!(model
        .reduce(set(InstallField::InstallerPath, "/mnt/media/other.exe"))
        .is_empty());
    assert_eq!(model.field_error(InstallField::InstallerPath), None);
    assert_eq!(
        model.field_text(InstallField::InstallerPath),
        "/mnt/media/other.exe"
    );
    assert_eq!(model.stage(), S::Idle);
}

#[test]
fn every_field_is_editable_and_updates_the_gate() {
    let mut model = InstallGameModel::new();
    for (index, field) in InstallField::ALL.into_iter().enumerate() {
        let value = if field == InstallField::RunnerMethod {
            "steam_applaunch".to_owned()
        } else {
            format!("value-{index}")
        };
        let effects = model.reduce(I::SetField {
            field,
            value: value.clone(),
        });
        // Only the profile name asks for something (the suggested prefix).
        if field == InstallField::ProfileName {
            assert!(
                matches!(effects.as_slice(), [E::ResolveDefaultPrefix { .. }]),
                "{effects:?}"
            );
        } else {
            assert!(effects.is_empty(), "{field:?}: {effects:?}");
        }
        assert_eq!(model.field_text(field), value, "{field:?}");
    }
    assert_eq!(
        model.form().launch_method(),
        crate::launch::LaunchMethod::SteamApplaunch
    );
    // Switching the runner changes the gate's checks.
    assert!(model
        .required_fields()
        .fields()
        .iter()
        .any(|f| f.id == "steam-app-id"));
    assert!(model.required_fields().is_ready());
    assert!(model
        .reduce(set(InstallField::RunnerMethod, "native"))
        .is_empty());
    assert_eq!(
        model.form().launch_method(),
        crate::launch::LaunchMethod::Native
    );
    assert!(!model
        .required_fields()
        .fields()
        .iter()
        .any(|f| f.id == "steam-app-id"));
    // An unknown method resolves to proton_run, as the backend does.
    let _ = model.reduce(set(InstallField::RunnerMethod, " something "));
    assert_eq!(
        model.form().launch_method(),
        crate::launch::LaunchMethod::ProtonRun
    );
}
