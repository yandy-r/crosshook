//! `RunExecutableModel` against the Classic `useRunExecutable.test.ts`
//! scenarios, with the cancel/stop and detached-start cases made explicit.

use crate::launch::LaunchPhase;
use crate::profile::editor::{ProtonInstallOption, ProtonInstalls};
use crate::testing::Script;
use crate::ViewModel;
use crate::{ServiceError, ServiceErrorKind};

use super::types::{RunCompletion, RunResult};
use super::{
    RunEffect as E, RunExecutableForm, RunExecutableModel, RunField, RunIntent as I, RunStage as S,
    RunStartError, RunValidationError, RunValidationOutcome as V,
};

const EXE: &str = "/mnt/media/setup.exe";
const PROTON: &str = "/proton/proton";
const RUN: &str = "run-1";

fn form(executable_path: &str, proton_path: &str) -> RunExecutableForm {
    RunExecutableForm {
        executable_path: executable_path.to_owned(),
        proton_path: proton_path.to_owned(),
        ..RunExecutableForm::default()
    }
}

fn request() -> RunExecutableForm {
    form(EXE, PROTON)
}

fn started(run_id: &str) -> RunResult {
    RunResult {
        message: "Executable launched.".to_owned(),
        helper_log_path: "/logs/run-executable.log".to_owned(),
        resolved_prefix_path: "/prefixes/_run-adhoc/setup".to_owned(),
        run_id: run_id.to_owned(),
    }
}

fn started_intent(generation: u64, run_id: &str) -> I {
    I::StartFinished {
        generation,
        result: Ok(started(run_id)),
    }
}

fn error(kind: ServiceErrorKind, message: &str) -> ServiceError {
    ServiceError::new(kind, message)
}

fn install(name: &str, path: &str, official: bool) -> ProtonInstallOption {
    ProtonInstallOption {
        name: name.to_owned(),
        path: path.to_owned(),
        is_official: official,
    }
}

/// A model whose form holds both required inputs (the preview effects of the
/// edits are dropped here).
fn filled() -> RunExecutableModel {
    let mut model = RunExecutableModel::new();
    let _ = model.reduce(I::SetField {
        field: RunField::ExecutablePath,
        value: EXE.to_owned(),
    });
    let _ = model.reduce(I::SetField {
        field: RunField::ProtonPath,
        value: PROTON.to_owned(),
    });
    model
}

/// A running `RUN`: filled, confirmed, validated, started.
fn running() -> RunExecutableModel {
    let mut model = filled();
    for intent in [
        I::StartConfirmed,
        I::Validated {
            generation: 1,
            outcome: V::Passed,
        },
        started_intent(1, RUN),
    ] {
        let _ = model.reduce(intent);
    }
    model
}

#[test]
fn mount_lists_proton_installs_and_a_loaded_list_is_sorted_and_labelled() {
    let installs = || {
        vec![
            install("GE-Proton", "/c/ge/proton", false),
            install("Proton 9", "/s/p9/proton", true),
            install("AMDPrefix", "/c/amd/proton", false),
        ]
    };
    let _ = Script::new(RunExecutableModel::new())
        .step(I::Mount, [E::ListProtonInstalls { request: 1 }])
        .assert_state(|m| {
            assert_eq!(
                m.proton_installs(),
                &ProtonInstalls::Loading(vec![], vec![])
            );
            assert_eq!(m.proton_options(), (&[][..], &[][..], None));
            assert_eq!(m.proton_error(), None);
        })
        .step(
            I::ProtonInstallsLoaded {
                request: 1,
                result: Ok(installs()),
            },
            [],
        )
        .assert_state(|m| {
            // Official first, then by name: the editor's sort and labels.
            let (list, labels, selected) = m.proton_options();
            let paths: Vec<&str> = list.iter().map(|i| i.path.as_str()).collect();
            assert_eq!(paths, ["/s/p9/proton", "/c/amd/proton", "/c/ge/proton"]);
            assert_eq!(labels, ["Proton 9", "AMDPrefix", "GE-Proton"]);
            assert_eq!(selected, None, "the form's Proton path is not among them");
        })
        // Detect again keeps the list while loading.
        .step(
            I::ReloadProtonInstalls,
            [E::ListProtonInstalls { request: 2 }],
        )
        .assert_state(|m| {
            assert!(matches!(m.proton_installs(), ProtonInstalls::Loading(l, _) if l.len() == 3));
        });
}

#[test]
fn a_failed_proton_discovery_keeps_the_path_editable_and_shows_its_error() {
    let _ = Script::new(RunExecutableModel::new())
        .step(I::Mount, [E::ListProtonInstalls { request: 1 }])
        .step(
            I::ProtonInstallsLoaded {
                request: 1,
                result: Err(error(ServiceErrorKind::Unavailable, "Steam is unavailable")),
            },
            [],
        )
        .assert_state(|m| {
            assert_eq!(m.proton_error(), Some("Steam is unavailable"));
            assert_eq!(m.proton_options().0.len(), 0);
            // The path stays editable, and the field has no error of its own.
            assert_eq!(m.field_error(RunField::ProtonPath), None);
            assert!(!m.can_start());
        })
        .step(
            I::SetField {
                field: RunField::ProtonPath,
                value: PROTON.to_owned(),
            },
            [],
        );
    let mut idle = RunExecutableModel::new();
    let _ = idle.reduce(I::Mount);
    let _ = idle.reduce(I::ProtonInstallsLoaded {
        request: 1,
        result: Err(error(ServiceErrorKind::Cancelled, "shutdown")),
    });
    assert_eq!(idle.proton_installs(), &ProtonInstalls::Idle);
}

#[test]
fn a_stale_proton_answer_is_ignored() {
    let _ = Script::new(RunExecutableModel::new())
        .step(I::Mount, [E::ListProtonInstalls { request: 1 }])
        .step(
            I::ReloadProtonInstalls,
            [E::ListProtonInstalls { request: 2 }],
        )
        .step(
            I::ProtonInstallsLoaded {
                request: 1,
                result: Ok(vec![install("old", "/old", false)]),
            },
            [],
        )
        .assert_state(|m| {
            assert!(matches!(m.proton_installs(), ProtonInstalls::Loading(l, _) if l.is_empty()));
        })
        .step(
            I::ProtonInstallsLoaded {
                request: 2,
                result: Ok(vec![install("new", "/new", false)]),
            },
            [],
        )
        .assert_state(|m| {
            assert!(
                matches!(m.proton_installs(), ProtonInstalls::Loaded(l, _) if l[0].path == "/new")
            );
        });
}

#[test]
fn editing_clears_the_field_error_and_asks_for_the_preview_once_required_inputs_are_set() {
    let _ = Script::new(RunExecutableModel::new())
        .step(
            I::SetField {
                field: RunField::ExecutablePath,
                value: format!("  {EXE} "),
            },
            [],
        )
        .assert_state(|m| {
            assert!(!m.can_start(), "the Proton path is still blank");
            assert!(!m.preview_loading());
        })
        .step(
            I::SetField {
                field: RunField::ProtonPath,
                value: PROTON.to_owned(),
            },
            [E::Preview {
                seq: 2,
                request: form(&format!("  {EXE} "), PROTON),
            }],
        )
        .assert_state(|m| {
            assert!(m.can_start());
            assert!(m.preview_loading());
            assert_eq!(m.preview(), None);
        })
        .step(
            I::PreviewLoaded {
                seq: 2,
                result: Err(error(
                    ServiceErrorKind::Validation { field: "game_path" },
                    "no",
                )),
            },
            [],
        )
        .assert_state(|m| {
            assert!(!m.preview_loading());
            assert_eq!(m.preview(), None, "a failed preview shows no detail");
        })
        // The prefix and working directory are part of the key.
        .step(
            I::SetField {
                field: RunField::PrefixPath,
                value: "/pfx".to_owned(),
            },
            [E::Preview {
                seq: 3,
                request: RunExecutableForm {
                    prefix_path: "/pfx".to_owned(),
                    ..form(&format!("  {EXE} "), PROTON)
                },
            }],
        );
}

#[test]
fn the_preview_clears_when_a_required_input_blanks_and_a_same_key_edit_asks_nothing() {
    let mut model = filled();
    let preview = I::PreviewLoaded {
        seq: 2,
        result: Err(error(ServiceErrorKind::Internal, "x")),
    };
    let _ = model.reduce(preview);
    // Whitespace-only edits of other fields keep the key: no request.
    let mut whitespace = model.clone();
    assert_eq!(
        whitespace.reduce(I::SetField {
            field: RunField::WorkingDirectory,
            value: "   ".to_owned(),
        }),
        vec![],
        "the trimmed key changed from empty to empty"
    );
    let mut trimmed = model.clone();
    assert_eq!(
        trimmed.reduce(I::SetField {
            field: RunField::ExecutablePath,
            value: format!("{EXE}   "),
        }),
        vec![],
        "the same trimmed executable asks nothing"
    );
    let effects = model.reduce(I::SetField {
        field: RunField::ProtonPath,
        value: "  ".to_owned(),
    });
    assert_eq!(effects, vec![], "a blank required input asks nothing");
    assert!(!model.can_start());
    assert!(!model.preview_loading());
    assert_eq!(model.preview(), None);
    // The non-editable field is refused.
    assert_eq!(
        model.reduce(I::SetField {
            field: RunField::SteamClientInstallPath,
            value: "/steam".to_owned(),
        }),
        vec![]
    );
    assert_eq!(model.field_text(RunField::SteamClientInstallPath), "");
}

#[test]
fn only_the_newest_preview_answer_applies() {
    let mut model = RunExecutableModel::new();
    let _ = model.reduce(I::SetField {
        field: RunField::ExecutablePath,
        value: EXE.to_owned(),
    });
    let _ = model.reduce(I::SetField {
        field: RunField::ProtonPath,
        value: PROTON.to_owned(),
    });
    let _ = model.reduce(I::SetField {
        field: RunField::WorkingDirectory,
        value: "/wd".to_owned(),
    });
    assert_eq!(
        model.reduce(I::PreviewLoaded {
            seq: 2,
            result: Err(error(ServiceErrorKind::Io, "late"))
        }),
        vec![]
    );
    assert!(model.preview_loading(), "the older answer changes nothing");
    let _ = model.reduce(I::PreviewLoaded {
        seq: 3,
        result: Err(error(ServiceErrorKind::Io, "current")),
    });
    assert!(!model.preview_loading());
}

#[test]
fn browse_picks_a_path_for_its_field_and_a_cancelled_chooser_changes_nothing() {
    let _ = Script::new(RunExecutableModel::new())
        .step(
            I::Browse(RunField::ExecutablePath),
            [E::PickPath {
                request: 1,
                field: RunField::ExecutablePath,
            }],
        )
        .step(
            I::Browse(RunField::PrefixPath),
            [E::PickPath {
                request: 2,
                field: RunField::PrefixPath,
            }],
        )
        .step(
            I::PathPicked {
                request: 1,
                field: RunField::ExecutablePath,
                result: Ok(Some("/late/pick.exe".to_owned())),
            },
            [],
        )
        .assert_state(|m| assert_eq!(m.field_text(RunField::ExecutablePath), ""))
        .step(
            I::PathPicked {
                request: 2,
                field: RunField::PrefixPath,
                result: Ok(None),
            },
            [],
        )
        .assert_state(|m| assert_eq!(m.field_text(RunField::PrefixPath), ""))
        // A picked path fills its field and clears its error.
        .step(
            I::Browse(RunField::ExecutablePath),
            [E::PickPath {
                request: 3,
                field: RunField::ExecutablePath,
            }],
        )
        .step(
            I::PathPicked {
                request: 3,
                field: RunField::ExecutablePath,
                result: Ok(Some(EXE.to_owned())),
            },
            [],
        )
        .assert_state(|m| assert_eq!(m.field_text(RunField::ExecutablePath), EXE))
        .step(I::Browse(RunField::SteamClientInstallPath), []);
}

#[test]
fn a_failed_chooser_explains_the_typed_path_fallback() {
    let mut model = filled();
    // A rejected validation put an error on the executable field.
    for intent in [
        I::StartConfirmed,
        I::Validated {
            generation: 1,
            outcome: V::Invalid(RunValidationError::ExecutablePathMissing),
        },
    ] {
        let _ = model.reduce(intent);
    }
    assert!(model.field_error(RunField::ExecutablePath).is_some());
    let _ = model.reduce(I::Browse(RunField::ExecutablePath));
    assert_eq!(
        model.reduce(I::PathPicked {
            request: 1,
            field: RunField::ExecutablePath,
            result: Err(error(
                ServiceErrorKind::Unavailable,
                "The file chooser is not available.",
            )),
        }),
        vec![]
    );
    // A general error replaces the field errors (Classic `applyCommandError`).
    assert_eq!(
        model.general_error(),
        Some("The file chooser is not available. Type the path instead.")
    );
    assert_eq!(model.field_error(RunField::ExecutablePath), None);
    // A cancelled chooser (shutdown race) is silent.
    let _ = model.reduce(I::Browse(RunField::PrefixPath));
    let _ = model.reduce(I::PathPicked {
        request: 2,
        field: RunField::PrefixPath,
        result: Err(error(ServiceErrorKind::Cancelled, "dropped")),
    });
    assert_eq!(
        model.general_error(),
        Some("The file chooser is not available. Type the path instead.")
    );
}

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
            assert!(m.can_cancel());
            assert!(!m.can_start());
            assert_eq!(m.status_text(), "Cancelling...");
            assert_eq!(m.hint_text(), "Waiting for the executable to exit.");
            assert_eq!(m.action_label(), "Cancelling...");
            assert_eq!(m.stage_label(), "Cancelling");
        })
        .step(I::Cancel, [])
        .step(I::Stop, [E::StopRun])
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Stopping);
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
            assert!(m.log_visible());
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

#[test]
fn the_confirmation_names_the_file_and_the_prefix() {
    let mut model = RunExecutableModel::new();
    let _ = model.reduce(I::SetField {
        field: RunField::ExecutablePath,
        value: " /mnt/media/Setup.exe ".to_owned(),
    });
    let _ = model.reduce(I::SetField {
        field: RunField::ProtonPath,
        value: PROTON.to_owned(),
    });
    assert_eq!(model.confirm_title(), "Run Setup.exe through Proton?");
    assert_eq!(
        model.prefix_hint(),
        "a new throwaway prefix under _run-adhoc/"
    );
    assert_eq!(
        model.confirm_body(),
        "This will spawn the executable inside a new throwaway prefix under _run-adhoc/ and stream its output below."
    );
    let _ = model.reduce(I::SetField {
        field: RunField::PrefixPath,
        value: " /pfx/game ".to_owned(),
    });
    assert_eq!(model.prefix_hint(), "/pfx/game");
    assert!(model
        .confirm_body()
        .starts_with("This will spawn the executable inside /pfx/game and"));
    // Backslashes and blanks.
    let _ = model.reduce(I::SetField {
        field: RunField::ExecutablePath,
        value: "C:\\games\\setup.msi".to_owned(),
    });
    assert_eq!(model.confirm_title(), "Run setup.msi through Proton?");
    let _ = model.reduce(I::SetField {
        field: RunField::ExecutablePath,
        value: "   ".to_owned(),
    });
    assert_eq!(model.confirm_title(), "Run executable through Proton?");
    let _ = model.reduce(I::SetField {
        field: RunField::ExecutablePath,
        value: "/".to_owned(),
    });
    // Classic `split('/').pop() || normalized`: the bare separator itself.
    assert_eq!(model.confirm_title(), "Run / through Proton?");
}

#[test]
fn run_is_refused_without_the_required_inputs_or_while_a_run_is_in_flight() {
    let mut model = RunExecutableModel::new();
    assert_eq!(model.reduce(I::RunPressed), vec![]);
    assert_eq!(
        model.reduce(I::StartConfirmed),
        vec![],
        "the gate holds without the dialog"
    );
    let _ = model.reduce(I::SetField {
        field: RunField::ExecutablePath,
        value: EXE.to_owned(),
    });
    assert_eq!(model.reduce(I::RunPressed), vec![], "no Proton path yet");
    let mut busy = running();
    assert_eq!(busy.reduce(I::RunPressed), vec![]);
    assert_eq!(busy.reduce(I::StartConfirmed), vec![], "a run is in flight");
    // After a failed run, Run is offered again.
    let mut failed = running();
    let _ = failed.reduce(I::Finished {
        run_id: RUN.to_owned(),
        completion: Some(RunCompletion {
            code: Some(1),
            signal: None,
        }),
    });
    assert_eq!(failed.reduce(I::RunPressed), vec![E::ConfirmStart]);
}

#[test]
fn every_validation_variant_knows_its_field_and_fixed_message() {
    for variant in RunValidationError::ALL {
        let field = variant.field();
        assert_eq!(RunField::from_id(field.id()), Some(field), "{variant:?}");
        assert!(field.picker().is_some(), "errors land on editable fields");
        assert!(variant.message().ends_with('.'), "{variant:?}");
    }
    assert_eq!(
        RunValidationError::ExecutablePathRequired.message(),
        "The executable path is required."
    );
    assert_eq!(
        RunValidationError::PrefixPathNotDirectory.field(),
        RunField::PrefixPath
    );
    assert_eq!(
        RunField::from_id("working_directory"),
        Some(RunField::WorkingDirectory)
    );
    assert_eq!(RunField::from_id("profile"), None);
    assert_eq!(RunField::SteamClientInstallPath.picker(), None);
}

#[test]
fn the_form_and_field_catalogue_match_classic() {
    let form = RunExecutableForm::default();
    assert_eq!(form.preview_key(), ["", "", "", ""]);
    assert!(!form.has_required());
    assert_eq!(RunField::ExecutablePath.label(), "Executable");
    assert_eq!(
        RunField::ExecutablePath.placeholder(),
        "/mnt/media/setup.exe or /mnt/media/installer.msi"
    );
    assert_eq!(RunField::ProtonPath.help(), "Pick a detected Proton install to fill this field automatically, or edit the path manually.");
    assert_eq!(RunField::PrefixPath.label(), "Prefix Path (optional)");
    assert_eq!(
        RunField::WorkingDirectory.placeholder(),
        "Defaults to the executable's parent directory"
    );
    assert_eq!(RunField::SteamClientInstallPath.picker(), None);
    assert_eq!(RunField::EDITABLE.len(), 4);
    let mut set = form.clone();
    set.set(RunField::WorkingDirectory, "/wd");
    assert_eq!(set.text(RunField::WorkingDirectory), "/wd");
}
