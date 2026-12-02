use super::*;

#[test]
fn reset_clears_everything_and_ignores_the_old_runs_late_events() {
    let mut model = running();
    let _ = model.reduce(I::Output {
        run_id: RUN.to_owned(),
    });
    assert_eq!(
        model.reduce(I::Reset),
        vec![E::CancelRun],
        "a run in flight is cancelled"
    );
    for field in [RunField::ExecutablePath, RunField::ProtonPath] {
        assert_eq!(model.field_text(field), "");
        assert_eq!(model.field_error(field), None);
    }
    assert_eq!(model.stage(), S::Idle);
    assert_eq!(model.result(), None);
    assert_eq!(model.run_id(), None);
    assert_eq!(model.error(), None);
    assert!(!model.log_visible());
    assert_eq!(model.preview(), None);
    assert!(!model.can_start());
    assert_eq!(
        model.reduce(I::Output {
            run_id: RUN.to_owned()
        }),
        vec![]
    );
    assert!(!model.log_visible());
    assert_eq!(
        model.reduce(I::Finished {
            run_id: RUN.to_owned(),
            completion: Some(RunCompletion {
                code: Some(0),
                signal: None
            }),
        }),
        vec![]
    );
    assert_eq!(model.stage(), S::Idle);
    assert_eq!(model.result(), None);
    // A run that already ended is not cancelled again by Reset.
    let mut done = running();
    let _ = done.reduce(I::Finished {
        run_id: RUN.to_owned(),
        completion: Some(RunCompletion {
            code: Some(0),
            signal: None,
        }),
    });
    assert_eq!(done.reduce(I::Reset), vec![]);
    assert_eq!(done.stage(), S::Idle);
    assert!(done.log_path().is_none());
    assert!(!done.log_visible());
}

#[test]
fn reset_does_not_cancel_a_busy_slot() {
    let mut model = filled();
    for intent in [
        I::StartConfirmed,
        I::Validated {
            generation: 1,
            outcome: V::Passed,
        },
        I::StartFinished {
            generation: 1,
            result: Err(RunStartError::Busy),
        },
    ] {
        let _ = model.reduce(intent);
    }
    assert_eq!(model.stage(), S::Busy);
    assert_eq!(
        model.reduce(I::Reset),
        vec![],
        "Classic leaves the earlier run alone"
    );
    assert_eq!(model.stage(), S::Idle);
}

#[test]
fn a_start_that_was_reset_while_in_flight_is_detached_and_cancelled() {
    let mut model = filled();
    for intent in [
        I::StartConfirmed,
        I::Validated {
            generation: 1,
            outcome: V::Passed,
        },
    ] {
        let _ = model.reduce(intent);
    }
    // Reset while `Start` is in flight: the cancel is asked at once...
    assert_eq!(model.reduce(I::Reset), vec![E::CancelRun]);
    // ...and again once the start answers: the orphan run must not survive.
    assert_eq!(model.reduce(started_intent(1, RUN)), vec![E::CancelRun]);
    assert_eq!(model.stage(), S::Idle);
    assert_eq!(model.run_id(), None);
    assert_eq!(model.result(), None);
    assert_eq!(
        model.reduce(I::Output {
            run_id: RUN.to_owned()
        }),
        vec![]
    );
    assert!(!model.log_visible());
    // A late validation answer of the reset start is ignored.
    let mut late = filled();
    let _ = late.reduce(I::StartConfirmed);
    let _ = late.reduce(I::Reset);
    assert_eq!(
        late.reduce(I::Validated {
            generation: 1,
            outcome: V::Passed
        }),
        vec![]
    );
    assert_eq!(late.stage(), S::Idle);
}

#[test]
fn a_detached_start_never_cancels_a_newer_run() {
    // A newer run is tracked: the window's slot is that run's. (Reset bumps
    // the generation, so the second start is generation 3.)
    let mut model = filled();
    for intent in [
        I::StartConfirmed,
        I::Validated {
            generation: 1,
            outcome: V::Passed,
        },
        I::Reset,
        I::SetField {
            field: RunField::ExecutablePath,
            value: EXE.to_owned(),
        },
        I::SetField {
            field: RunField::ProtonPath,
            value: PROTON.to_owned(),
        },
        I::StartConfirmed,
        I::Validated {
            generation: 3,
            outcome: V::Passed,
        },
        started_intent(3, "run-2"),
    ] {
        let _ = model.reduce(intent);
    }
    assert_eq!(model.run_id(), Some("run-2"));
    assert_eq!(model.reduce(started_intent(1, RUN)), vec![], "no cancel");
    assert_eq!(model.stage(), S::Running);
    assert_eq!(model.run_id(), Some("run-2"));
    // A newer start is in flight: same restraint.
    let mut pending = filled();
    for intent in [
        I::StartConfirmed,
        I::Validated {
            generation: 1,
            outcome: V::Passed,
        },
        I::Reset,
        I::SetField {
            field: RunField::ExecutablePath,
            value: EXE.to_owned(),
        },
        I::SetField {
            field: RunField::ProtonPath,
            value: PROTON.to_owned(),
        },
        I::StartConfirmed,
        I::Validated {
            generation: 3,
            outcome: V::Passed,
        },
    ] {
        let _ = pending.reduce(intent);
    }
    assert_eq!(pending.reduce(started_intent(1, RUN)), vec![]);
    assert_eq!(pending.stage(), S::Preparing);
    // A stale answer that is not a started run changes nothing.
    let mut stale = filled();
    let _ = stale.reduce(I::StartConfirmed);
    let _ = stale.reduce(I::Reset);
    assert_eq!(
        stale.reduce(I::StartFinished {
            generation: 1,
            result: Err(RunStartError::Runtime(error(ServiceErrorKind::Io, "late"))),
        }),
        vec![]
    );
    assert_eq!(stale.stage(), S::Idle);
    assert_eq!(stale.error(), None);
}

#[test]
fn a_stale_orphan_frees_a_busy_slot() {
    // Reset during a start, then a second start refused because the orphan
    // still holds the slot: the orphan's late answer cancels it and the
    // busy state ends with it.
    let mut model = filled();
    for intent in [
        I::StartConfirmed,
        I::Validated {
            generation: 1,
            outcome: V::Passed,
        },
        I::Reset,
        I::SetField {
            field: RunField::ExecutablePath,
            value: EXE.to_owned(),
        },
        I::SetField {
            field: RunField::ProtonPath,
            value: PROTON.to_owned(),
        },
        I::StartConfirmed,
        I::Validated {
            generation: 3,
            outcome: V::Passed,
        },
        I::StartFinished {
            generation: 3,
            result: Err(RunStartError::Busy),
        },
    ] {
        let _ = model.reduce(intent);
    }
    assert_eq!(model.stage(), S::Busy);
    assert_eq!(model.reduce(started_intent(1, RUN)), vec![E::CancelRun]);
    assert_eq!(model.stage(), S::Idle);
    assert!(model.can_start());
}
