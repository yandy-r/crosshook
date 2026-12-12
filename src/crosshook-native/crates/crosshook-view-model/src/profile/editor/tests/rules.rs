//! Validation rules, field metadata and pure helpers.

use super::*;
use crate::form::FormModel as _;
use crate::profile::editor::sections::identity::{derived_working_directory, parent_directory};
use crate::profile::editor::state::{proton_install_labels, sort_proton_installs};
use crate::profile::editor::validation::{check_prefix_dependency, is_valid_steam_app_id};

#[test]
fn steam_app_id_rule_matches_classic() {
    for ok in ["", "0", "570", "123456789012"] {
        assert!(is_valid_steam_app_id(ok), "{ok:?}");
    }
    for bad in ["1234567890123", " 570", "57a", "-1", "١٢", "5.7"] {
        assert!(!is_valid_steam_app_id(bad), "{bad:?}");
    }
}

#[test]
fn steam_app_id_inline_error_only_for_proton_run() {
    let mut editor = opened();
    editor.reduce(text(ProfileField::RuntimeSteamAppId, "x"));
    assert!(editor
        .field_error(ProfileField::RuntimeSteamAppId)
        .is_some());
    editor.reduce(Intent::SetLaunchMethod(LaunchMethod::SteamApplaunch));
    assert_eq!(editor.field_error(ProfileField::RuntimeSteamAppId), None);
    // Classic never validates the steam_applaunch App ID inline.
    editor.reduce(text(ProfileField::SteamAppId, "x"));
    assert_eq!(editor.field_error(ProfileField::SteamAppId), None);
}

#[test]
fn prefix_dependency_rules_and_messages() {
    let existing = vec!["dotnet48".to_owned()];
    assert_eq!(
        check_prefix_dependency(" vcrun2019 ", &existing),
        Ok("vcrun2019".to_owned())
    );
    for bad in ["", "-flag", "Upper", "a b", "_x", &"a".repeat(65)] {
        assert_eq!(
            check_prefix_dependency(bad, &existing)
                .unwrap_err()
                .message(),
            validation::PREFIX_DEPENDENCY_INVALID,
            "{bad:?}"
        );
    }
    assert!(check_prefix_dependency(&"a".repeat(64), &existing).is_ok());
    assert_eq!(
        check_prefix_dependency("dotnet48", &existing)
            .unwrap_err()
            .message(),
        "dotnet48 is already declared."
    );
}

#[test]
fn prefix_dependencies_add_and_remove_through_the_form() {
    let mut editor = Script::new(opened())
        .step(Intent::DependencyInput("Bad".to_owned()), [])
        .step(Intent::AddDependency, [])
        .assert_state(|e| {
            assert_eq!(
                e.dependency_error(),
                Some(validation::PREFIX_DEPENDENCY_INVALID)
            );
            assert!(!e.is_dirty());
        })
        .step(Intent::DependencyInput("dxvk".to_owned()), [])
        .assert_state(|e| assert_eq!(e.dependency_error(), None))
        .step(Intent::AddDependency, [])
        .assert_state(|e| {
            assert_eq!(e.draft().trainer.required_protontricks, ["dxvk"]);
            assert_eq!(e.dependency_input(), "");
            assert!(e.form().is_dirty(ProfileField::PrefixDependencies));
        })
        .step(Intent::RemoveDependency("dxvk".to_owned()), [])
        .into_inner();
    assert!(!editor.is_dirty());
    assert_eq!(
        editor.take_signals(),
        [EditorSignal::Announce {
            message: validation::PREFIX_DEPENDENCY_INVALID.to_owned(),
            assertive: true,
        }]
    );
}

#[test]
fn network_isolation_is_forced_off_for_network_trainers() {
    let editor = Script::new(opened())
        .assert_state(|e| {
            let view = e.network_isolation();
            assert!(view.checked && !view.disabled);
            assert_eq!(view.help, NETWORK_ISOLATION_HELP);
        })
        .step(Intent::SetTrainerType("wemod".to_owned()), [])
        .step(Intent::SetNetworkIsolation(false), [])
        .into_inner();
    let view = editor.network_isolation();
    assert!(!view.checked && view.disabled);
    assert_eq!(
        view.help,
        "Disabled \u{2014} WeMod requires network access."
    );
    assert!(
        editor.draft().trainer.network_isolation,
        "stored value untouched"
    );
}

#[test]
fn trainer_gamescope_edits_replace_the_trainer_config_and_drive_the_notice() {
    let mut editor = Editor::default();
    editor.reduce(Intent::Mount);
    editor.reduce(Intent::ContextLoaded(Ok(context())));
    editor.reduce(Intent::Open(OpenTarget::Existing("Alpha".to_owned())));
    let mut draft = saved_draft();
    draft.trainer.game_gamescope = GamescopeRecord {
        enabled: true,
        frame_rate_limit: Some(60),
        ..GamescopeRecord::default()
    };
    editor.reduce(Intent::Loaded {
        request: rid(1),
        result: loaded(Some("Alpha"), draft),
    });
    assert_eq!(
        editor.trainer_gamescope_notice(),
        Some(TRAINER_GAMESCOPE_DERIVED)
    );

    // An edit on the derived config writes it as the trainer's own.
    let materialized = GamescopeRecord {
        enabled: true,
        frame_rate_limit: Some(30),
        ..GamescopeRecord::default()
    };
    editor.reduce(Intent::SetTrainerGamescope(materialized.clone()));
    assert_eq!(editor.draft().trainer.gamescope, materialized);
    assert!(editor.form().is_dirty(ProfileField::TrainerGamescope));
    assert_eq!(editor.trainer_gamescope_notice(), None);
    assert_eq!(
        editor.draft().trainer.game_gamescope.frame_rate_limit,
        Some(60),
        "the game config is never edited here"
    );

    // Switched off, it is generated from the game again (Classic re-derives).
    editor.reduce(Intent::SetTrainerGamescope(GamescopeRecord {
        enabled: false,
        ..materialized
    }));
    assert_eq!(
        editor.trainer_gamescope_notice(),
        Some(TRAINER_GAMESCOPE_DERIVED)
    );
    assert!(editor.form().is_dirty(ProfileField::TrainerGamescope));
}

#[test]
fn a_trainer_gamescope_merge_copies_only_the_trainer_config() {
    let mut mine = ProfileDraft::default();
    mine.trainer.gamescope.enabled = true;
    mine.trainer.game_gamescope.enabled = true;
    let mut disk = ProfileDraft::default();
    disk.trainer.game_gamescope.frame_rate_limit = Some(90);
    assert!(disk.field_changed(&mine, ProfileField::TrainerGamescope));
    disk.copy_field(&mine, ProfileField::TrainerGamescope);
    assert!(disk.trainer.gamescope.enabled);
    assert_eq!(disk.trainer.game_gamescope.frame_rate_limit, Some(90));
    assert!(!disk.trainer.game_gamescope.enabled);
    assert!(!disk.field_changed(&mine, ProfileField::TrainerGamescope));
}

#[test]
fn trainer_type_catalog_falls_back_with_classic_message() {
    let mut editor = Editor::default();
    assert_eq!(editor.trainer_types(), TrainerTypeOption::fallback());
    editor.reduce(Intent::ContextLoaded(Err(ServiceError::new(
        ServiceErrorKind::Unavailable,
        "catalog unavailable.",
    ))));
    assert_eq!(editor.trainer_types(), TrainerTypeOption::fallback());
    assert_eq!(
        editor.trainer_types_error().as_deref(),
        Some("catalog unavailable. Showing \"Unknown\" only until the catalog loads.")
    );
    assert_eq!(editor.global_umu_preference(), UmuPreference::Auto);
}

fn context_with(names: &[&str]) -> EditorContext {
    EditorContext {
        profile_names: names.iter().map(|name| (*name).to_owned()).collect(),
        ..context()
    }
}

#[test]
fn refreshing_the_context_reads_the_names_again_once_the_first_load_answered() {
    let mut editor = Editor::default();
    // Before any mount, a refresh is the first load.
    assert_eq!(editor.reduce(Intent::RefreshContext), [Effect::LoadContext]);
    // While that load is in flight, another asks nothing.
    assert!(editor.reduce(Intent::RefreshContext).is_empty());
    editor.reduce(Intent::ContextLoaded(Ok(context_with(&["Alpha"]))));
    assert_eq!(editor.profile_name_suggestions(), ["Alpha"]);

    assert_eq!(editor.reduce(Intent::RefreshContext), [Effect::LoadContext]);
    editor.reduce(Intent::ContextLoaded(Ok(context_with(&["Alpha", "Beta"]))));
    assert_eq!(
        editor.profile_name_suggestions(),
        ["Alpha", "Beta"],
        "the new names replace the old"
    );
}

#[test]
fn a_failed_refresh_keeps_the_context_the_editor_has() {
    let mut editor = Editor::default();
    editor.reduce(Intent::Mount);
    editor.reduce(Intent::ContextLoaded(Ok(context_with(&["Alpha"]))));
    editor.reduce(Intent::RefreshContext);
    editor.reduce(Intent::ContextLoaded(Err(ServiceError::new(
        ServiceErrorKind::Unavailable,
        "profiles unavailable.",
    ))));
    assert_eq!(editor.profile_name_suggestions(), ["Alpha"]);
    assert_eq!(editor.trainer_types_error(), None);
    assert_eq!(
        editor.trainer_types().len(),
        2,
        "the trainer catalog is not dropped"
    );
}

#[test]
fn text_suggestions_come_verbatim_from_the_context_and_the_known_verbs() {
    let mut editor = Editor::default();
    assert!(
        editor.profile_name_suggestions().is_empty(),
        "nothing until the context loads"
    );
    assert_eq!(
        editor.prefix_dependency_suggestions(),
        validation::KNOWN_PREFIX_DEPENDENCIES
    );
    assert_eq!(validation::KNOWN_PREFIX_DEPENDENCIES[0], "dotnet48");
    editor.reduce(Intent::ContextLoaded(Ok(context())));
    assert_eq!(
        editor.profile_name_suggestions(),
        ["Alpha", "Beta", "gamma"],
        "verbatim, in the context's order, neither sorted nor filtered"
    );
    // Typing changes nothing about them and asks nothing.
    editor.reduce(Intent::Open(OpenTarget::New));
    editor.reduce(Intent::Loaded {
        request: rid(1),
        result: loaded(None, ProfileDraft::default()),
    });
    assert!(editor
        .reduce(text(ProfileField::ProfileName, "alp"))
        .is_empty());
    assert_eq!(
        editor.profile_name_suggestions(),
        ["Alpha", "Beta", "gamma"]
    );
    assert!(!editor.hints_in_flight());
    // A context that failed to load lists nothing.
    let mut editor = Editor::default();
    editor.reduce(Intent::ContextLoaded(Err(ServiceError::new(
        ServiceErrorKind::Unavailable,
        "profiles unavailable.",
    ))));
    assert!(editor.profile_name_suggestions().is_empty());
    assert_eq!(
        editor.prefix_dependency_suggestions(),
        validation::KNOWN_PREFIX_DEPENDENCIES
    );
}

#[test]
fn paths_derive_like_classic_helpers() {
    assert_eq!(parent_directory(" C:\\Games\\a.exe "), "C:/Games");
    assert_eq!(parent_directory("/a.exe"), "");
    assert_eq!(parent_directory("a.exe"), "");
    assert_eq!(
        derived_working_directory("/a/x.exe", "/b/y.exe", " /a "),
        "/b"
    );
    assert_eq!(derived_working_directory("/a/x.exe", "/b/y.exe", ""), "/b");
    assert_eq!(
        derived_working_directory("/a/x.exe", "/b/y.exe", "/c"),
        "/c"
    );
}

#[test]
fn art_sources_follow_custom_path_then_app_id() {
    let mut editor = opened();
    assert_eq!(
        editor.art_source(ProfileField::CoverArtPath),
        ArtSource::NotSet
    );
    assert_eq!(editor.cover_art_source_label(), "None");
    editor.reduce(text(ProfileField::RuntimeSteamAppId, " 570 "));
    assert_eq!(
        editor.art_source(ProfileField::PortraitArtPath),
        ArtSource::Auto
    );
    assert_eq!(editor.cover_art_source_label(), "Steam");
    editor.reduce(text(ProfileField::CoverArtPath, "/art/c.png"));
    assert_eq!(
        editor.art_source(ProfileField::CoverArtPath).label(),
        "Custom"
    );
}

#[test]
fn proton_installs_sort_and_label_like_classic() {
    let install = |name: &str, path: &str, official| ProtonInstallOption {
        name: name.to_owned(),
        path: path.to_owned(),
        is_official: official,
    };
    let mut installs = vec![
        install("GE-Proton9", "/c/ge", false),
        install("Proton 9.0", "/s/p9", true),
        install("", "/c/blank", false),
        install("proton 9.0", "/c/p9", false),
        install("Proton 9.0", "/c/dup", false),
    ];
    sort_proton_installs(&mut installs);
    let paths: Vec<_> = installs.iter().map(|i| i.path.as_str()).collect();
    assert_eq!(paths, ["/s/p9", "/c/blank", "/c/ge", "/c/dup", "/c/p9"]);
    assert_eq!(
        proton_install_labels(&installs),
        [
            "Proton 9.0 (Steam)",
            "Unnamed Proton install",
            "GE-Proton9",
            "Proton 9.0 (Custom)",
            "proton 9.0",
        ]
    );
}

#[test]
fn field_metadata_is_consistent() {
    use std::collections::HashSet;
    let ids: HashSet<_> = ALL_FIELDS.iter().map(|f| f.id()).collect();
    assert_eq!(ids.len(), ALL_FIELDS.len());
    for &method in &[
        LaunchMethod::SteamApplaunch,
        LaunchMethod::ProtonRun,
        LaunchMethod::Native,
    ] {
        for &section in EditorSection::ALL {
            for &field in section.fields(method) {
                assert_eq!(field.section(), section, "{field:?}");
                let has_picker = field.picker(method).is_some();
                let browsable = matches!(field.kind(), FieldKind::Path | FieldKind::ProtonPath);
                assert_eq!(has_picker, browsable, "{field:?}");
            }
        }
    }
    // Every field shows for at least one method.
    for &field in ALL_FIELDS {
        assert!(
            [
                LaunchMethod::SteamApplaunch,
                LaunchMethod::ProtonRun,
                LaunchMethod::Native
            ]
            .iter()
            .any(|&m| field.visible(m)),
            "{field:?}"
        );
    }
    assert_eq!(
        ProfileField::ExecutablePath
            .picker(LaunchMethod::Native)
            .unwrap()
            .title,
        "Select Linux Game Executable"
    );
}

#[test]
fn only_game_executable_and_trainer_pickers_remember_picks() {
    use crate::file_dialog::RecentList;
    for &method in &[
        LaunchMethod::SteamApplaunch,
        LaunchMethod::ProtonRun,
        LaunchMethod::Native,
    ] {
        for &field in ALL_FIELDS {
            let expected = match field {
                ProfileField::ExecutablePath => Some(RecentList::Game),
                ProfileField::TrainerPath => Some(RecentList::Trainer),
                _ => None,
            };
            if let Some(spec) = field.picker(method) {
                assert_eq!(spec.recent, expected, "{field:?} {method:?}");
            }
        }
    }
}
