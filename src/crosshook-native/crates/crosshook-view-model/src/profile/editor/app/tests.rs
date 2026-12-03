use crosshook_core::profile::{normalize_profile, GameProfile, GamescopeConfig};
use crosshook_core::umu_database::CsvCoverage as CoreCsvCoverage;
use proptest::prelude::*;

use super::*;
use crate::launch::options::{GamescopeEdit, GamescopeFlag};
use crate::profile::editor::normalize_app_id;
use crate::profile::editor::validation::is_valid_steam_app_id;

/// Classic `createEmptyProfile()` as it crosses IPC (JSON), verbatim.
const CLASSIC_EMPTY_PROFILE: &str = r#"{
  "game": { "name": "", "executable_path": "" },
  "trainer": { "path": "", "type": "", "loading_mode": "source_directory" },
  "injection": {
    "dll_paths": [], "inject_on_launch": [], "loaded_hooks": [],
    "method": "disabled", "stage": "trainer_launch", "timeout_ms": 0,
    "fallback": "warn_and_continue"
  },
  "steam": {
    "enabled": false, "app_id": "", "compatdata_path": "", "proton_path": "",
    "launcher": { "icon_path": "", "display_name": "" }
  },
  "runtime": {
    "prefix_path": "", "proton_path": "", "working_directory": "", "steam_app_id": "",
    "umu_game_id": "", "umu_store": "", "umu_codename": ""
  },
  "launch": {
    "method": "proton_run",
    "optimizations": { "enabled_option_ids": [] },
    "command_arguments": { "enabled_argument_ids": [], "custom_args": [] },
    "presets": {}, "active_preset": "", "custom_env_vars": {}
  }
}"#;

fn profile(json: &str) -> GameProfile {
    serde_json::from_str(json).expect("profile JSON")
}

/// A `proton_run` profile with values the editor does not show.
fn alpha() -> GameProfile {
    profile(
        r#"{
          "game": { "name": "Alpha", "executable_path": "/games/alpha/alpha.exe" },
          "trainer": { "path": "/t/a.exe", "type": "fling", "loading_mode": "copy_to_prefix",
                       "trainer_type": "", "required_protontricks": ["dxvk"] },
          "steam": { "enabled": false, "app_id": "", "compatdata_path": "", "proton_path": "",
                     "launcher": { "icon_path": "/i.png", "display_name": "Alpha" } },
          "runtime": { "prefix_path": "/pfx", "proton_path": "/p/proton",
                       "working_directory": "/games/alpha", "steam_app_id": "1245620",
                       "umu_preference": "proton" },
          "launch": { "method": "proton_run", "active_preset": "performance",
                      "custom_env_vars": { "DXVK_ASYNC": "1" },
                      "optimizations": { "enabled_option_ids": ["use_gamemode"] },
                      "presets": { "performance": { "enabled_option_ids": ["use_gamemode"] } },
                      "gamescope": { "enabled": true, "fullscreen": true, "borderless": true } }
        }"#,
    )
}

#[test]
fn unchanged_draft_writes_the_base_back_unchanged() {
    for base in [alpha(), empty_profile(), GameProfile::default()] {
        let draft = ProfileDraft::from_profile(&base, "Alpha");
        assert_eq!(apply_draft(&base, &draft), base);
    }
}

#[test]
fn draft_reads_every_editor_value() {
    let draft = ProfileDraft::from_profile(&alpha(), "Alpha");
    assert_eq!(draft.identity.name, "Alpha");
    assert_eq!(draft.runtime.launch_method, LaunchMethod::ProtonRun);
    assert_eq!(draft.runtime.umu_preference, Some(UmuPreference::Proton));
    assert_eq!(draft.runtime.runtime_steam_app_id, "1245620");
    assert_eq!(
        draft.trainer.trainer_type, "unknown",
        "blank shows as unknown"
    );
    assert_eq!(draft.trainer.loading_mode, TrainerLoadingMode::CopyToPrefix);
    assert_eq!(draft.trainer.required_protontricks, ["dxvk"]);
    assert!(draft.trainer.network_isolation);
    let shown = trainer_gamescope_display(&draft.trainer);
    assert!(shown.config.enabled && shown.from_game);
    assert_eq!(draft.media.launcher_icon_path, "/i.png");
}

#[test]
fn only_changed_fields_are_written() {
    let base = alpha();
    let mut draft = ProfileDraft::from_profile(&base, "Alpha");
    draft.identity.game_name = "Alpha 2".to_owned();
    draft.runtime.umu_store = "gog".to_owned();
    draft.trainer.loading_mode = TrainerLoadingMode::SourceDirectory;
    let saved = apply_draft(&base, &draft);
    let mut expected = base.clone();
    expected.game.name = "Alpha 2".to_owned();
    expected.runtime.umu_store = "gog".to_owned();
    expected.trainer.loading_mode = crosshook_core::profile::TrainerLoadingMode::SourceDirectory;
    assert_eq!(saved, expected);
    // A blank trainer_type is kept blank (shown as "unknown").
    assert_eq!(saved.trainer.trainer_type, "");
}

#[test]
fn runner_method_also_sets_steam_enabled() {
    let base = alpha();
    let mut draft = ProfileDraft::from_profile(&base, "Alpha");
    draft.runtime.launch_method = LaunchMethod::SteamApplaunch;
    let saved = apply_draft(&base, &draft);
    assert_eq!(saved.launch.method, "steam_applaunch");
    assert!(saved.steam.enabled);
}

#[test]
fn a_trainer_gamescope_edit_writes_the_shown_config_with_the_edit() {
    // Classic's `onChange` replaces `launch.trainer_gamescope` with the
    // config it shows plus the edit, materializing a derived config.
    let base = alpha();
    let mut draft = ProfileDraft::from_profile(&base, "Alpha");
    let shown = trainer_gamescope_display(&draft.trainer).config;
    draft.trainer.gamescope = shown
        .apply(&GamescopeEdit::Flag(GamescopeFlag::Hdr, true))
        .expect("a flag edit applies");
    let saved = apply_draft(&base, &draft);
    let expected = GamescopeConfig {
        enabled: true,
        fullscreen: false,
        borderless: false,
        hdr_enabled: true,
        ..base.launch.gamescope.clone()
    };
    assert_eq!(saved.launch.trainer_gamescope, expected);
    let reloaded = ProfileDraft::from_profile(&saved, "Alpha");
    assert!(!trainer_gamescope_display(&reloaded.trainer).from_game);

    let mut plain = GameProfile::default();
    plain.launch.method = "proton_run".to_owned();
    let mut draft = ProfileDraft::from_profile(&plain, "P");
    let shown = trainer_gamescope_display(&draft.trainer);
    assert!(!shown.config.enabled && !shown.from_game);
    draft.trainer.gamescope = shown
        .config
        .apply(&GamescopeEdit::Enabled(true))
        .expect("enable applies");
    let saved = apply_draft(&plain, &draft);
    assert_eq!(
        saved.launch.trainer_gamescope,
        GamescopeConfig {
            enabled: true,
            ..GamescopeConfig::default()
        }
    );
}

#[test]
fn empty_profile_matches_classic_create_empty_profile() {
    let classic = profile(CLASSIC_EMPTY_PROFILE);
    assert_eq!(
        normalize_profile(empty_profile()),
        normalize_profile(classic.clone())
    );
    assert_eq!(
        ProfileDraft::from_profile(&empty_profile(), ""),
        ProfileDraft::default()
    );
    assert_eq!(
        ProfileDraft::from_profile(&classic, ""),
        ProfileDraft::default()
    );
}

#[test]
fn core_conversions_keep_every_value() {
    use crosshook_core::steam::ProtonInstall;
    let install = ProtonInstall {
        name: "GE".to_owned(),
        path: "/c/ge/proton".into(),
        is_official: false,
        ..ProtonInstall::default()
    };
    assert_eq!(
        ProtonInstallOption::from(&install),
        ProtonInstallOption {
            name: "GE".to_owned(),
            path: "/c/ge/proton".to_owned(),
            is_official: false,
        }
    );
    let result = SteamAutoPopulateResult {
        app_id_state: SteamAutoPopulateFieldState::Found,
        app_id: "570".to_owned(),
        compatdata_state: SteamAutoPopulateFieldState::Ambiguous,
        compatdata_path: "/c".into(),
        proton_state: SteamAutoPopulateFieldState::NotFound,
        proton_path: "".into(),
        diagnostics: vec!["d".to_owned()],
        manual_hints: vec!["h".to_owned()],
    };
    let converted = AutoPopulateResult::from(result);
    assert_eq!(converted.app_id.state, DiscoveryState::Found);
    assert_eq!(converted.compatdata_path.value, "/c");
    assert_eq!(converted.proton_path.state, DiscoveryState::NotFound);
    assert_eq!(converted.manual_hints, ["h"]);
    for &value in UmuPreference::ALL {
        assert_eq!(UmuPreference::from(CoreUmu::from(value)), value);
    }
}

proptest! {
    #[test]
    fn steam_app_id_rule_agrees_with_core(value in "[0-9a-z١ .-]{0,14}") {
        prop_assert_eq!(
            is_valid_steam_app_id(&value),
            crosshook_core::steam::validate_steam_app_id(&value).is_ok()
        );
    }
}

#[test]
fn unchecking_a_game_derived_trainer_gamescope_shows_it_derived_again() {
    // Classic `resolveTrainerGamescopeForDisplay` re-derives a disabled
    // trainer config from an enabled game config, and so does core.
    let base = alpha();
    let mut draft = ProfileDraft::from_profile(&base, "Alpha");
    let shown = trainer_gamescope_display(&draft.trainer).config;
    draft.trainer.gamescope = shown
        .apply(&GamescopeEdit::Enabled(false))
        .expect("disable applies");
    let saved = apply_draft(&base, &draft);
    assert_eq!(
        saved.launch.trainer_gamescope,
        GamescopeConfig {
            enabled: false,
            fullscreen: false,
            borderless: false,
            ..base.launch.gamescope.clone()
        },
        "the derived values are written, switched off"
    );
    let reloaded = trainer_gamescope_display(&ProfileDraft::from_profile(&saved, "Alpha").trainer);
    assert!(reloaded.config.enabled && reloaded.from_game);
    assert_eq!(reloaded.config, shown);
}

#[test]
fn apply_draft_onto_replays_only_the_users_edits_on_another_profile() {
    let base = alpha();
    let mut draft = ProfileDraft::from_profile(&base, "Alpha");
    draft.identity.game_name = "Mine".to_owned();
    let mut theirs = base.clone();
    theirs.runtime.prefix_path = "/their/pfx".to_owned();
    theirs.game.name = "Theirs".to_owned();

    let merged = apply_draft_onto(&theirs, &base, &draft);

    assert_eq!(merged.game.name, "Mine");
    assert_eq!(merged.runtime.prefix_path, "/their/pfx");
    assert_eq!(
        apply_draft(&base, &draft),
        apply_draft_onto(&base, &base, &draft)
    );
}

#[test]
fn umu_game_id_is_loaded_context_that_no_field_edits_or_writes() {
    let mut base = alpha();
    base.runtime.umu_game_id = "umu-42".to_owned();
    let draft = ProfileDraft::from_profile(&base, "Alpha");
    assert_eq!(draft.runtime.umu_game_id, "umu-42");
    assert_eq!(draft.runtime.umu_app_id(), "umu-42");
    // Not a field: the draft reads it, never writes it, and two drafts that
    // differ only in it are not dirty under any field.
    for &field in ALL_FIELDS {
        assert_ne!(field.id(), "runtime.umu_game_id");
        assert!(
            !draft.field_changed(&ProfileDraft::from_profile(&alpha(), "Alpha"), field),
            "{field:?}"
        );
    }
    let mut edited = draft.clone();
    edited.runtime.runtime_steam_app_id = "440".to_owned();
    let saved = apply_draft(&base, &edited);
    assert_eq!(saved.runtime.umu_game_id, "umu-42");
    assert_eq!(saved.runtime.steam_app_id, "440");
    let reloaded = ProfileDraft::from_profile(&saved, "Alpha");
    assert_eq!(reloaded, edited, "the save semantics are unchanged");
    // A blank one reads empty and the umu app id falls through.
    base.runtime.umu_game_id.clear();
    let draft = ProfileDraft::from_profile(&base, "Alpha");
    assert_eq!(draft.runtime.umu_game_id, "");
    assert_eq!(draft.runtime.umu_app_id(), "1245620");
    assert_eq!(ProfileDraft::default().runtime.umu_game_id, "");
}

#[test]
fn hint_conversions_map_core_one_to_one() {
    use crosshook_core::steam_metadata::normalize_app_id as core_normalize_app_id;
    let core = CoreLookupResult {
        app_id: "570".to_owned(),
        state: CoreLookupState::Stale,
        app_details: Some(CoreAppDetails {
            name: Some("Dota 2".to_owned()),
            short_description: None,
            header_image: Some("https://img".to_owned()),
            genres: vec![CoreGenre {
                id: "1".to_owned(),
                description: "Action".to_owned(),
            }],
        }),
        from_cache: true,
        is_stale: true,
    };
    assert_eq!(
        SteamMetadataLookupResult::from(core.clone()),
        SteamMetadataLookupResult {
            app_id: "570".to_owned(),
            state: SteamMetadataLookupState::Stale,
            app_details: Some(SteamAppDetails {
                name: Some("Dota 2".to_owned()),
                short_description: None,
                header_image: Some("https://img".to_owned()),
                genres: vec![SteamGenre {
                    id: "1".to_owned(),
                    description: "Action".to_owned(),
                }],
            }),
            from_cache: true,
            is_stale: true,
        }
    );
    for (core, ours) in [
        (CoreLookupState::Idle, SteamMetadataLookupState::Idle),
        (CoreLookupState::Ready, SteamMetadataLookupState::Ready),
        (CoreLookupState::Stale, SteamMetadataLookupState::Stale),
        (
            CoreLookupState::Unavailable,
            SteamMetadataLookupState::Unavailable,
        ),
    ] {
        assert_eq!(SteamMetadataLookupState::from(core), ours);
    }
    let suggestion = ProtonSuggestion {
        status: ProtonMatchStatus::Missing,
        community_version: Some("GE-9".to_owned()),
        matched_install_name: None,
        recommended_version: Some("GE-Proton9-27".to_owned()),
    };
    assert_eq!(
        ProtonSuggestion::from(CoreSuggestion {
            status: CoreMatchStatus::Missing,
            community_version: Some("GE-9".to_owned()),
            matched_install_name: None,
            recommended_version: Some("GE-Proton9-27".to_owned()),
        }),
        suggestion
    );
    for (core, ours) in [
        (CoreMatchStatus::Matched, ProtonMatchStatus::Matched),
        (CoreMatchStatus::Missing, ProtonMatchStatus::Missing),
        (CoreMatchStatus::Unknown, ProtonMatchStatus::Unknown),
    ] {
        assert_eq!(ProtonMatchStatus::from(core), ours);
    }
    // The umu coverage answer converts through the launch module's type.
    let coverage: crate::launch::preview::CsvCoverage = CoreCsvCoverage::Missing.into();
    assert_eq!(coverage, crate::launch::preview::CsvCoverage::Missing);
    for value in [" 570 ", "570", "", "  ", "12a", "1.5"] {
        assert_eq!(
            Some(normalize_app_id(value)).filter(|id| !id.is_empty()),
            core_normalize_app_id(value).as_deref()
        );
    }
}

proptest! {
    #[test]
    fn metadata_app_id_rule_agrees_with_core(value in "[0-9a-z١ .-]{0,14}") {
        let core = crosshook_core::steam_metadata::normalize_app_id(&value);
        prop_assert_eq!(
            Some(normalize_app_id(&value)).filter(|id| !id.is_empty()),
            core.as_deref()
        );
    }
}
