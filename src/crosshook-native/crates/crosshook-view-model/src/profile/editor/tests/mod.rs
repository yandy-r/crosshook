//! Reducer tests (`testing::Script`). The base type is a `u8` marker: the
//! editor only carries it from load to save.

mod art;
mod async_helpers;
mod hints;
mod persisted;
mod rules;
mod save;
mod save_launch;

use super::*;
use crate::error::{ServiceError, ServiceErrorKind};
use crate::launch::options::GamescopeRecord;
use crate::launch::LaunchMethod;
use crate::testing::Script;
use crate::ViewModel;

type Editor = ProfileEditor<u8>;
type Intent = EditorIntent<u8>;
type Effect = EditorEffect<u8>;

fn rid(n: u64) -> RequestId {
    RequestId(n)
}

fn context() -> EditorContext {
    EditorContext {
        configured_steam_client_install_path: "/steam".to_owned(),
        discovered_steam_client_path: "/steam-default".to_owned(),
        has_writable_proton_install_root: true,
        trainer_types: vec![
            TrainerTypeOption {
                id: "unknown".to_owned(),
                display_name: "Unknown".to_owned(),
                requires_network: false,
            },
            TrainerTypeOption {
                id: "wemod".to_owned(),
                display_name: "WeMod".to_owned(),
                requires_network: true,
            },
        ],
        trainer_types_error: None,
        global_umu_preference: UmuPreference::Auto,
        offline_mode: false,
        has_steamgriddb_api_key: true,
        profile_names: vec!["Alpha".to_owned(), "Beta".to_owned(), "gamma".to_owned()],
    }
}

fn saved_draft() -> ProfileDraft {
    let mut draft = ProfileDraft::default();
    draft.identity.name = "Alpha".to_owned();
    draft.identity.game_name = "Alpha Game".to_owned();
    draft.identity.executable_path = "/games/alpha/alpha.exe".to_owned();
    draft.runtime.working_directory = "/games/alpha".to_owned();
    draft
}

fn loaded(name: Option<&str>, draft: ProfileDraft) -> Result<Box<LoadedProfile<u8>>, ServiceError> {
    Ok(Box::new(LoadedProfile {
        name: name.map(str::to_owned),
        base: 7,
        draft,
    }))
}

/// An answer that leaves no suggestion (the advisory path shows nothing).
fn no_suggestion() -> Result<ProtonSuggestion, ServiceError> {
    Ok(ProtonSuggestion::default())
}

/// The suggestion lookup `Alpha` starts on load (rid 3).
fn suggestion_effect(request: u64, game_name: &str, root: Option<&str>) -> Effect {
    Effect::LoadProtonSuggestion {
        request: rid(request),
        game_name: game_name.to_owned(),
        steam_client_path: root_input(root),
    }
}

fn root_input(root: Option<&str>) -> SteamClientPathInput {
    SteamClientPathInput {
        compatdata_path: String::new(),
        configured_default: root.unwrap_or_default().to_owned(),
    }
}

fn compatdata_input(path: &str) -> SteamClientPathInput {
    SteamClientPathInput {
        compatdata_path: path.to_owned(),
        configured_default: String::new(),
    }
}

/// A game metadata lookup of `app_id`.
fn metadata_effect(request: u64, app_id: &str) -> Effect {
    Effect::FetchGameMetadata {
        request: rid(request),
        app_id: app_id.to_owned(),
    }
}

/// A umu coverage check of `app_id`.
fn umu_effect(request: u64, app_id: &str) -> Effect {
    Effect::CheckUmuCoverage {
        request: rid(request),
        app_id: app_id.to_owned(),
    }
}

/// Mounted, context loaded, `Alpha` open, Proton installs requested (rid 2)
/// and answered with nothing, and the runtime suggestion (rid 3) answered
/// with none.
fn opened() -> Editor {
    opened_with(context())
}

/// [`opened`] under another context (offline or without an API key).
fn opened_with(context: EditorContext) -> Editor {
    Script::new(Editor::default())
        .step(Intent::Mount, [Effect::LoadContext])
        .step(Intent::ContextLoaded(Ok(context)), [])
        .step(
            Intent::Open(OpenTarget::Existing("Alpha".to_owned())),
            [Effect::LoadProfile {
                request: rid(1),
                name: "Alpha".to_owned(),
            }],
        )
        .step(
            Intent::Loaded {
                request: rid(1),
                result: loaded(Some("Alpha"), saved_draft()),
            },
            [
                Effect::ListProtonInstalls {
                    request: rid(2),
                    steam_client_path: root_input(Some("/steam")),
                },
                suggestion_effect(3, "Alpha Game", Some("/steam")),
            ],
        )
        .step(
            Intent::ProtonInstallsLoaded {
                request: rid(2),
                result: Ok(Vec::new()),
            },
            [],
        )
        .step(
            Intent::ProtonSuggestionLoaded {
                request: rid(3),
                result: no_suggestion(),
            },
            [],
        )
        .into_inner()
}

fn text(field: ProfileField, value: &str) -> Intent {
    Intent::SetText {
        field,
        value: value.to_owned(),
    }
}

fn validation(field: &'static str, message: &str) -> ServiceError {
    ServiceError::validation(field, message)
}

#[test]
fn empty_draft_matches_classic_create_empty_profile() {
    let draft = ProfileDraft::default();
    assert_eq!(draft.runtime.launch_method, LaunchMethod::ProtonRun);
    assert_eq!(draft.trainer.trainer_type, "unknown");
    assert_eq!(
        draft.trainer.loading_mode,
        TrainerLoadingMode::SourceDirectory
    );
    assert!(draft.trainer.network_isolation);
    assert_eq!(draft.trainer.gamescope, GamescopeRecord::default());
    assert!(!draft.trainer.gamescope_from_game());
    assert_eq!(draft.runtime.umu_preference, None);
    for &field in ALL_FIELDS.iter().filter(|f| f.is_text()) {
        assert_eq!(draft.text(field), Some(""), "{field:?}");
    }
    assert!(draft.trainer.required_protontricks.is_empty());
}

#[test]
fn mount_loads_context_once() {
    let _ = Script::new(Editor::default())
        .step(Intent::Mount, [Effect::LoadContext])
        .step(Intent::Mount, []);
}

#[test]
fn proton_installs_wait_for_context_and_profile() {
    let _ = Script::new(Editor::default())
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
        .step(
            Intent::ContextLoaded(Ok(context())),
            [Effect::ListProtonInstalls {
                request: rid(2),
                steam_client_path: root_input(Some("/steam")),
            }],
        );
}

#[test]
fn typing_emits_no_effects_and_tracks_dirty_per_field() {
    let editor = Script::new(opened())
        .step(text(ProfileField::GameName, "Alpha Gam"), [])
        .assert_state(|e| {
            assert!(e.form().is_dirty(ProfileField::GameName));
            assert!(!e.form().is_dirty(ProfileField::ExecutablePath));
            assert!(e.can_save());
        })
        .step(text(ProfileField::GameName, "Alpha Game"), [])
        .into_inner();
    assert!(!editor.is_dirty());
    assert!(!editor.can_save());
}

#[test]
fn executable_path_derives_the_working_directory_like_classic() {
    let _ = Script::new(opened())
        .step(text(ProfileField::ExecutablePath, "/other/beta.exe"), [])
        .assert_state(|e| assert_eq!(e.draft().runtime.working_directory, "/other"))
        .step(text(ProfileField::WorkingDirectory, "/custom"), [])
        .step(text(ProfileField::ExecutablePath, "/third/gamma.exe"), [])
        .assert_state(|e| assert_eq!(e.draft().runtime.working_directory, "/custom"));
}

#[test]
fn profile_name_is_locked_once_saved() {
    let editor = Script::new(opened())
        .step(text(ProfileField::ProfileName, "Renamed"), [])
        .into_inner();
    assert_eq!(editor.draft().identity.name, "Alpha");
    assert!(!editor.is_editable(ProfileField::ProfileName));
}

#[test]
fn trainer_section_is_hidden_for_native() {
    let _ = Script::new(opened())
        .step(Intent::SelectSection(EditorSection::Trainer), [])
        .assert_state(|e| assert_eq!(e.section(), EditorSection::Trainer))
        .step(Intent::SetLaunchMethod(LaunchMethod::Native), [])
        .assert_state(|e| {
            assert_eq!(e.section(), EditorSection::Runtime);
            assert!(!e.sections().contains(&EditorSection::Trainer));
            assert_eq!(
                e.fields(EditorSection::Runtime),
                &[ProfileField::LaunchMethod, ProfileField::WorkingDirectory]
            );
        })
        .step(Intent::SelectSection(EditorSection::Trainer), [])
        .assert_state(|e| assert_eq!(e.section(), EditorSection::Runtime));
}

#[test]
fn stale_load_answers_are_ignored() {
    let _ = Script::new(opened())
        .step(
            Intent::Open(OpenTarget::Existing("Beta".to_owned())),
            [Effect::LoadProfile {
                request: rid(4),
                name: "Beta".to_owned(),
            }],
        )
        .step(
            Intent::Loaded {
                request: rid(1),
                result: loaded(Some("Old"), ProfileDraft::default()),
            },
            [],
        )
        .assert_state(|e| {
            assert_eq!(e.load_state(), &LoadState::Loading);
            assert!(!e.is_editable(ProfileField::GameName));
        })
        .step(
            Intent::Loaded {
                request: rid(4),
                result: Err(ServiceError::new(ServiceErrorKind::NotFound, "missing")),
            },
            [],
        )
        .assert_state(|e| assert_eq!(e.load_state(), &LoadState::Failed("missing".to_owned())));
}
