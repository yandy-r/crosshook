//! Save: client validation, focus and announcements, backend error mapping,
//! the post-save reload.

use super::*;

fn save_effect(id: u64, name: &str, draft: ProfileDraft, is_new: bool) -> Effect {
    Effect::Save {
        id: submit_id(id),
        request: Box::new(SaveProfileRequest {
            name: name.to_owned(),
            base: 7,
            draft,
            is_new,
            launch: None,
        }),
    }
}

fn submit_id(n: u64) -> crate::SubmitId {
    crate::SubmitId::nth(n)
}

#[test]
fn blank_name_and_path_block_the_save_and_focus_the_first() {
    let mut editor = Script::new(Editor::default())
        .step(Intent::Mount, [Effect::LoadContext])
        .step(
            Intent::Open(OpenTarget::New),
            [Effect::CreateProfile { request: rid(1) }],
        )
        .step(
            Intent::Loaded {
                request: rid(1),
                result: loaded(None, ProfileDraft::default()),
            },
            [],
        )
        .step(Intent::SelectSection(EditorSection::Media), [])
        .step(Intent::Save, [])
        .into_inner();
    assert_eq!(
        editor.field_error(ProfileField::ProfileName).as_deref(),
        Some(validation::PROFILE_NAME_REQUIRED)
    );
    assert_eq!(
        editor.field_error(ProfileField::ExecutablePath).as_deref(),
        Some(validation::EXECUTABLE_REQUIRED)
    );
    assert_eq!(editor.section(), EditorSection::Identity);
    assert_eq!(
        editor.take_signals(),
        [
            EditorSignal::Focus(ProfileField::ProfileName),
            EditorSignal::Announce {
                message: "Profile Name: Profile name is required.".to_owned(),
                assertive: true,
            },
        ]
    );
    assert!(editor.take_signals().is_empty());
    // Typing clears that field's error only.
    let editor = Script::new(editor)
        .step(text(ProfileField::ProfileName, "New"), [])
        .into_inner();
    assert_eq!(editor.field_error(ProfileField::ProfileName), None);
    assert!(editor.field_error(ProfileField::ExecutablePath).is_some());
}

#[test]
fn new_profile_saves_with_trimmed_name_then_reloads_and_locks_the_name() {
    let mut draft = ProfileDraft::default();
    draft.identity.name = "  Gamma  ".to_owned();
    draft.identity.executable_path = "/g/gamma.exe".to_owned();
    draft.runtime.working_directory = "/g".to_owned();
    let mut editor = Script::new(Editor::default())
        .step(
            Intent::Open(OpenTarget::New),
            [Effect::CreateProfile { request: rid(1) }],
        )
        .step(
            Intent::Loaded {
                request: rid(1),
                result: loaded(None, ProfileDraft::default()),
            },
            [],
        )
        .step(text(ProfileField::ProfileName, "  Gamma  "), [])
        .step(text(ProfileField::ExecutablePath, "/g/gamma.exe"), [])
        .step(Intent::Save, [save_effect(1, "Gamma", draft.clone(), true)])
        .assert_state(|e| {
            assert!(e.is_saving());
            assert!(!e.can_save());
        })
        // A second Save while one is in flight does nothing and says nothing.
        .step(Intent::Save, [])
        .step(
            Intent::SaveFinished {
                id: submit_id(1),
                result: Ok(()),
            },
            [Effect::LoadProfile {
                request: rid(2),
                name: "Gamma".to_owned(),
            }],
        )
        .into_inner();
    assert_eq!(
        editor.take_signals(),
        [EditorSignal::Announce {
            message: SAVED_MESSAGE.to_owned(),
            assertive: false,
        }]
    );
    assert_eq!(editor.saved_name(), Some("Gamma"));
    assert!(!editor.is_editable(ProfileField::ProfileName));
    // The reload shows what the writer normalized.
    let mut normalized = draft;
    normalized.identity.name = "Gamma".to_owned();
    normalized.identity.game_name = "gamma".to_owned();
    let _ = Script::new(editor)
        .step(
            Intent::Loaded {
                request: rid(2),
                result: loaded(Some("Gamma"), normalized),
            },
            // No context loaded in this script, so no Proton discovery yet;
            // but the profile is saved now, so the runtime suggestion is
            // asked for its (normalized) game name.
            [suggestion_effect(3, "gamma", None)],
        )
        .assert_state(|e| {
            assert_eq!(e.draft().identity.game_name, "gamma");
            assert!(!e.is_dirty());
        });
}

#[test]
fn reload_after_save_keeps_edits_made_meanwhile() {
    let mut draft = saved_draft();
    draft.identity.game_name = "Edited".to_owned();
    let _ = Script::new(opened())
        .step(text(ProfileField::GameName, "Edited"), [])
        .step(Intent::Save, [save_effect(1, "Alpha", draft, false)])
        .step(text(ProfileField::GameName, "Edited again"), [])
        .step(
            Intent::SaveFinished {
                id: submit_id(1),
                result: Ok(()),
            },
            [Effect::LoadProfile {
                request: rid(4),
                name: "Alpha".to_owned(),
            }],
        )
        .step(
            Intent::Loaded {
                request: rid(4),
                result: loaded(Some("Alpha"), saved_draft()),
            },
            // The reload is a load: the suggestion follows the edited
            // (unsaved) game name, as Classic's effect follows `gameName`.
            [suggestion_effect(5, "Edited again", Some("/steam"))],
        )
        .assert_state(|e| {
            assert_eq!(e.draft().identity.game_name, "Edited again");
            assert!(e.is_dirty());
            assert_eq!(e.load_state(), &LoadState::Ready);
        });
}

#[test]
fn reload_after_save_follows_the_game_gamescope_on_disk() {
    let mut draft = saved_draft();
    draft.identity.game_name = "Edited".to_owned();
    let mut reloaded = saved_draft();
    reloaded.trainer.game_gamescope.enabled = true;
    reloaded.trainer.game_gamescope.frame_rate_limit = Some(90);
    let _ = Script::new(opened())
        .step(text(ProfileField::GameName, "Edited"), [])
        .step(Intent::Save, [save_effect(1, "Alpha", draft, false)])
        .step(text(ProfileField::GameName, "Edited again"), [])
        .step(
            Intent::SaveFinished {
                id: submit_id(1),
                result: Ok(()),
            },
            [Effect::LoadProfile {
                request: rid(4),
                name: "Alpha".to_owned(),
            }],
        )
        .step(
            Intent::Loaded {
                request: rid(4),
                result: loaded(Some("Alpha"), reloaded),
            },
            [suggestion_effect(5, "Edited again", Some("/steam"))],
        )
        .assert_state(|e| {
            assert_eq!(e.draft().identity.game_name, "Edited again");
            assert_eq!(e.draft().trainer.game_gamescope.frame_rate_limit, Some(90));
            assert!(!e.form().is_dirty(ProfileField::TrainerGamescope));
        });
}

#[test]
fn backend_validation_error_lands_on_its_field_and_takes_focus() {
    let mut draft = saved_draft();
    draft.runtime.runtime_steam_app_id = "12a".to_owned();
    let mut editor = Script::new(opened())
        .step(text(ProfileField::RuntimeSteamAppId, "12a"), [])
        .assert_state(|e| {
            // Inline check while typing; it does not block the save.
            assert_eq!(
                e.field_error(ProfileField::RuntimeSteamAppId).as_deref(),
                Some(validation::STEAM_APP_ID_DIGITS)
            );
        })
        .step(Intent::Save, [save_effect(1, "Alpha", draft, false)])
        .step(
            Intent::SaveFinished {
                id: submit_id(1),
                result: Err(validation(
                    "runtime.steam_app_id",
                    "Invalid Steam App ID in runtime section: Steam App ID must contain only numeric digits (0-9)",
                )),
            },
            [],
        )
        .into_inner();
    assert_eq!(editor.section(), EditorSection::Runtime);
    assert_eq!(
        editor.field_error(ProfileField::RuntimeSteamAppId).as_deref(),
        Some("Invalid Steam App ID in runtime section: Steam App ID must contain only numeric digits (0-9)")
    );
    let signals = editor.take_signals();
    assert_eq!(
        signals[0],
        EditorSignal::Focus(ProfileField::RuntimeSteamAppId)
    );
    assert!(matches!(
        &signals[1],
        EditorSignal::Announce {
            assertive: true,
            ..
        }
    ));
}

#[test]
fn name_errors_map_from_the_profile_field_id() {
    let editor = Script::new(opened())
        .step(text(ProfileField::GameName, "x"), [])
        .into_inner();
    let mut editor = editor;
    let effects = editor.reduce(Intent::Save);
    let Some(Effect::Save { id, .. }) = effects.into_iter().next() else {
        panic!("expected a save");
    };
    editor.reduce(Intent::SaveFinished {
        id,
        result: Err(validation("profile", "invalid profile name: a/b")),
    });
    assert_eq!(
        editor.field_error(ProfileField::ProfileName).as_deref(),
        Some("invalid profile name: a/b")
    );
}

#[test]
fn other_errors_show_as_a_banner_and_are_announced() {
    let mut editor = opened();
    editor.reduce(text(ProfileField::GameName, "x"));
    let Some(Effect::Save { id, .. }) = editor.reduce(Intent::Save).into_iter().next() else {
        panic!("expected a save");
    };
    editor.reduce(Intent::SaveFinished {
        id,
        result: Err(ServiceError::new(ServiceErrorKind::Io, "permission denied")),
    });
    assert_eq!(
        editor.form_error().map(|e| e.message.as_str()),
        Some("permission denied")
    );
    assert_eq!(
        editor.take_signals(),
        [EditorSignal::Announce {
            message: "permission denied".to_owned(),
            assertive: true,
        }]
    );
    assert!(editor.can_save());
}

#[test]
fn cancelled_save_returns_to_idle_silently() {
    let mut editor = opened();
    editor.reduce(text(ProfileField::GameName, "x"));
    let Some(Effect::Save { id, .. }) = editor.reduce(Intent::Save).into_iter().next() else {
        panic!("expected a save");
    };
    editor.reduce(Intent::SaveFinished {
        id,
        result: Err(ServiceError::new(ServiceErrorKind::Cancelled, "")),
    });
    assert!(editor.take_signals().is_empty());
    assert!(editor.form_error().is_none());
    assert!(editor.can_save());
}

fn start_save(editor: &mut Editor) -> crate::SubmitId {
    match editor.reduce(Intent::Save).into_iter().next() {
        Some(Effect::Save { id, .. }) => id,
        other => panic!("expected a save, got {other:?}"),
    }
}

#[test]
fn open_during_a_save_waits_for_the_save_result() {
    let mut editor = opened();
    editor.reduce(text(ProfileField::GameName, "x"));
    let id = start_save(&mut editor);
    assert!(editor
        .reduce(Intent::Open(OpenTarget::Existing("Beta".to_owned())))
        .is_empty());
    let effects = editor.reduce(Intent::SaveFinished {
        id,
        result: Err(ServiceError::new(ServiceErrorKind::Io, "disk full")),
    });
    // The failure is reported, then the requested profile opens.
    assert!(matches!(
        editor.take_signals().as_slice(),
        [EditorSignal::Announce {
            assertive: true,
            ..
        }]
    ));
    assert!(matches!(
        effects.as_slice(),
        [Effect::LoadProfile { name, .. }] if name == "Beta"
    ));
}

#[test]
fn a_revert_during_a_save_is_written_by_the_next_save() {
    let mut editor = opened();
    editor.reduce(text(ProfileField::GameName, "B"));
    let id = start_save(&mut editor);
    editor.reduce(text(ProfileField::GameName, "Alpha Game"));
    let reload = editor.reduce(Intent::SaveFinished { id, result: Ok(()) });
    let Some(Effect::LoadProfile { request, .. }) = reload.into_iter().next() else {
        panic!("expected the post-save reload");
    };
    let mut on_disk = saved_draft();
    on_disk.identity.game_name = "B".to_owned();
    editor.reduce(Intent::Loaded {
        request,
        result: Ok(Box::new(LoadedProfile {
            name: Some("Alpha".to_owned()),
            base: 9,
            draft: on_disk,
        })),
    });
    assert_eq!(editor.draft().identity.game_name, "Alpha Game");
    // The next save carries the reloaded base, so the revert differs from it.
    let effects = editor.reduce(Intent::Save);
    assert!(matches!(
        effects.as_slice(),
        [Effect::Save { request, .. }] if request.base == 9
    ));
}

#[test]
fn the_name_is_locked_while_the_first_save_runs() {
    let mut editor = Script::new(Editor::default())
        .step(
            Intent::Open(OpenTarget::New),
            [Effect::CreateProfile { request: rid(1) }],
        )
        .step(
            Intent::Loaded {
                request: rid(1),
                result: loaded(None, ProfileDraft::default()),
            },
            [],
        )
        .step(text(ProfileField::ProfileName, "Foo"), [])
        .step(text(ProfileField::ExecutablePath, "/f.exe"), [])
        .into_inner();
    start_save(&mut editor);
    editor.reduce(text(ProfileField::ProfileName, "Foobar"));
    assert_eq!(editor.draft().identity.name, "Foo");
}

#[test]
fn hidden_field_errors_go_to_the_banner_without_focus() {
    let mut editor = opened();
    editor.reduce(Intent::SetLaunchMethod(LaunchMethod::SteamApplaunch));
    let id = start_save(&mut editor);
    editor.reduce(Intent::SaveFinished {
        id,
        result: Err(validation("runtime.steam_app_id", "bad id")),
    });
    assert_eq!(editor.hidden_field_errors(), ["Steam App ID: bad id"]);
    assert_eq!(
        editor.take_signals(),
        [EditorSignal::Announce {
            message: "Steam App ID: bad id".to_owned(),
            assertive: true,
        }]
    );
}

#[test]
fn save_is_refused_after_a_failed_open() {
    let mut editor = opened();
    editor.reduce(text(ProfileField::GameName, "x"));
    editor.reduce(Intent::Open(OpenTarget::Existing("Gone".to_owned())));
    editor.reduce(Intent::Loaded {
        request: rid(4),
        result: Err(ServiceError::new(ServiceErrorKind::NotFound, "missing")),
    });
    assert!(editor.reduce(Intent::Save).is_empty());
    assert!(!editor.can_save());
    assert_eq!(
        editor.take_signals(),
        [EditorSignal::Announce {
            message: "missing".to_owned(),
            assertive: true,
        }]
    );
}
