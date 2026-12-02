use super::*;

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
