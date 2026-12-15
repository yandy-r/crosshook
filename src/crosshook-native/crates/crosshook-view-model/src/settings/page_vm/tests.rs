//! Settings page flows driven through [`SettingsPageModel`] with
//! `testing::Script`.

use super::super::page::{RendererChoice, RendererSource, SettingsSection};
use super::super::page_model::{
    PageEffect, PageIntent, RendererInfo, SectionSave, SettingsEdit, SettingsPatch,
    SettingsSnapshot,
};
use super::SettingsPageModel;
use crate::error::{ServiceError, ServiceErrorKind};
use crate::secret::Secret;
use crate::ViewModel;

fn snapshot() -> SettingsSnapshot {
    SettingsSnapshot::default()
}

fn loaded_vm() -> SettingsPageModel {
    let mut vm = SettingsPageModel::new();
    vm.reduce(PageIntent::Loaded(snapshot()));
    vm
}

fn save_effect(effects: &[PageEffect]) -> (SettingsSection, super::super::page_model::SaveId) {
    match effects {
        [PageEffect::SaveSection { section, id, .. }] => (*section, *id),
        other => panic!("expected one SaveSection, got {other:?}"),
    }
}

#[test]
fn edit_emits_patch_with_only_changed_trimmed_fields() {
    let mut vm = loaded_vm();
    let effects = vm.reduce(PageIntent::Edit(SettingsEdit::DefaultProtonPath(
        "  /opt/proton  ".to_owned(),
    )));
    let [PageEffect::SaveSection { section, patch, .. }] = effects.as_slice() else {
        panic!("expected SaveSection, got {effects:?}");
    };
    assert_eq!(*section, SettingsSection::General);
    assert_eq!(
        patch.as_ref(),
        &SettingsPatch {
            default_proton_path: Some("/opt/proton".to_owned()),
            ..Default::default()
        }
    );
    assert_eq!(vm.save_state(SettingsSection::General), SectionSave::Saving);
}

#[test]
fn reverting_while_a_save_is_pending_still_persists_the_revert() {
    let mut vm = loaded_vm();
    let first = vm.reduce(PageIntent::Edit(SettingsEdit::AutoLoad(true)));
    assert!(matches!(first.as_slice(), [PageEffect::SaveSection { .. }]));
    // Back to the stored value before the debounced save lands: the
    // final draft wins, so a second patch carries the reverted value
    // (the writer merges newest-wins).
    let second = vm.reduce(PageIntent::Edit(SettingsEdit::AutoLoad(false)));
    match second.as_slice() {
        [PageEffect::SaveSection { patch, .. }] => {
            assert_eq!(patch.auto_load_last_profile, Some(false));
        }
        other => panic!("expected a reversion SaveSection, got {other:?}"),
    }
    // With nothing in flight, editing back to baseline is pristine.
    let mut vm = loaded_vm();
    let effects = vm.reduce(PageIntent::Edit(SettingsEdit::AutoLoad(false)));
    assert!(effects.is_empty(), "{effects:?}");
}

#[test]
fn invalid_numbers_block_the_save_and_name_the_field() {
    for (edit, field) in [
        (SettingsEdit::UiScale("3.5".to_owned()), "ui_scale"),
        (
            SettingsEdit::RecentLimit("0".to_owned()),
            "recent_files_limit",
        ),
        (
            SettingsEdit::ConfigHistory("2".to_owned()),
            "config_history_max_revisions",
        ),
    ] {
        let mut vm = loaded_vm();
        let effects = vm.reduce(PageIntent::Edit(edit));
        assert!(effects.is_empty());
        assert!(vm.field_error(field).is_some(), "{field}");
    }
}

#[test]
fn save_success_rebaselines_and_stale_results_are_ignored() {
    let mut vm = loaded_vm();
    let effects = vm.reduce(PageIntent::Edit(SettingsEdit::AutoLoad(true)));
    let (section, id) = save_effect(&effects);
    let mut saved = snapshot();
    saved.auto_load_last_profile = true;

    // A stale id changes nothing.
    vm.reduce(PageIntent::SaveFinished {
        section,
        id: super::super::page_model::SaveId(999),
        result: Ok(saved.clone()),
    });
    assert_eq!(vm.save_state(section), SectionSave::Saving);
    assert!(!vm.snapshot().auto_load_last_profile);

    vm.reduce(PageIntent::SaveFinished {
        section,
        id,
        result: Ok(saved),
    });
    assert_eq!(vm.save_state(section), SectionSave::Saved);
    assert!(vm.snapshot().auto_load_last_profile);
    // Pristine again: re-applying the same value emits nothing.
    assert!(vm
        .reduce(PageIntent::Edit(SettingsEdit::AutoLoad(true)))
        .is_empty());
}

#[test]
fn save_failure_shows_per_section_error_and_retry_resends() {
    let mut vm = loaded_vm();
    let effects = vm.reduce(PageIntent::Edit(SettingsEdit::AutoLoad(true)));
    let (section, id) = save_effect(&effects);
    vm.reduce(PageIntent::SaveFinished {
        section,
        id,
        result: Err(ServiceError::new(ServiceErrorKind::Io, "disk full")),
    });
    assert_eq!(
        vm.save_state(section),
        SectionSave::Failed("disk full".to_owned())
    );
    let retry = vm.reduce(PageIntent::RetrySave(section));
    assert!(matches!(retry.as_slice(), [PageEffect::SaveSection { .. }]));
}

#[test]
fn renderer_restart_tracks_draft_against_effective_and_override() {
    let mut snap = snapshot();
    snap.renderer = RendererInfo {
        persisted: RendererChoice::Auto,
        effective: RendererChoice::Auto,
        requested: RendererChoice::Auto,
        source: RendererSource::Settings,
        reason: String::new(),
    };
    let mut vm = SettingsPageModel::new();
    vm.reduce(PageIntent::Loaded(snap));
    assert!(!vm.renderer_restart_needed());
    vm.reduce(PageIntent::Edit(SettingsEdit::Renderer(RendererChoice::Gl)));
    assert!(vm.renderer_restart_needed());

    // With a flag override, even re-selecting the persisted value needs
    // the banner: the override still wins after the save.
    let mut snap = snapshot();
    snap.renderer = RendererInfo {
        persisted: RendererChoice::Gl,
        effective: RendererChoice::Vulkan,
        requested: RendererChoice::Vulkan,
        source: RendererSource::Flag,
        reason: String::new(),
    };
    let mut vm = SettingsPageModel::new();
    vm.reduce(PageIntent::Loaded(snap));
    assert!(vm.renderer_restart_needed());

    // `auto` running a fallback renderer: the `auto` draft needs no restart.
    let mut snap = snapshot();
    snap.renderer = RendererInfo {
        persisted: RendererChoice::Auto,
        effective: RendererChoice::Lavapipe,
        requested: RendererChoice::Auto,
        source: RendererSource::Settings,
        reason: "the previous renderer could not open a window".to_owned(),
    };
    let mut vm = SettingsPageModel::new();
    vm.reduce(PageIntent::Loaded(snap));
    assert!(!vm.renderer_restart_needed());
    vm.reduce(PageIntent::Edit(SettingsEdit::Renderer(
        RendererChoice::Lavapipe,
    )));
    assert!(vm.renderer_restart_needed());
}

#[test]
fn profiles_restart_tracks_the_typed_directory() {
    let mut vm = loaded_vm();
    assert!(!vm.profiles_restart_needed());
    vm.reduce(PageIntent::Edit(SettingsEdit::ProfilesDirectory(
        "/elsewhere".to_owned(),
    )));
    assert!(vm.profiles_restart_needed());
}

#[test]
fn steam_key_saves_only_through_the_dedicated_effect_and_stays_redacted() {
    let mut vm = loaded_vm();
    // Typing alone never emits a section save.
    let effects = vm.reduce(PageIntent::Edit(SettingsEdit::SteamKey(Secret::new(
        "sgdb-secret-123",
    ))));
    assert!(effects.is_empty());
    let effects = vm.reduce(PageIntent::SaveSteamKey);
    match effects.as_slice() {
        [PageEffect::SaveSteamKey { key: Some(key) }] => {
            assert_eq!(key.expose(), "sgdb-secret-123");
            assert!(!format!("{effects:?}").contains("sgdb-secret-123"));
        }
        other => panic!("expected SaveSteamKey, got {other:?}"),
    }
    vm.reduce(PageIntent::SteamKeyFinished(
        Ok(true),
        Secret::new("sgdb-secret-123"),
    ));
    assert!(vm.snapshot().has_steamgriddb_key);
    assert_eq!(vm.steam_key_notice(), Some("API key saved."));
    assert!(vm.draft().steamgriddb_key.is_empty());

    // Empty key: Save is a no-op; Clear still goes through the effect.
    assert!(vm.reduce(PageIntent::SaveSteamKey).is_empty());
    assert_eq!(
        vm.reduce(PageIntent::ClearSteamKey),
        vec![PageEffect::SaveSteamKey { key: None }]
    );
}

#[test]
fn a_failed_superseded_save_reemits_its_unconfirmed_fields() {
    let mut vm = loaded_vm();
    // First edit (auto-load) starts a save; a second field edits while
    // it is in flight, superseding its id.
    let first = vm.reduce(PageIntent::Edit(SettingsEdit::AutoLoad(true)));
    let (section, first_id) = save_effect(&first);
    let second = vm.reduce(PageIntent::Edit(SettingsEdit::DefaultProtonPath(
        "/opt/proton".to_owned(),
    )));
    let (_, second_id) = save_effect(&second);
    assert_ne!(first_id, second_id);
    // The first write fails late: its field must be re-emitted, not lost.
    let retry = vm.reduce(PageIntent::SaveFinished {
        section,
        id: first_id,
        result: Err(ServiceError::new(ServiceErrorKind::Io, "disk full")),
    });
    match retry.as_slice() {
        [PageEffect::SaveSection { patch, .. }] => {
            assert_eq!(patch.auto_load_last_profile, Some(true));
            assert_eq!(patch.default_proton_path.as_deref(), Some("/opt/proton"));
        }
        other => panic!("expected a recovery SaveSection, got {other:?}"),
    }
}

#[test]
fn edits_made_before_the_first_load_survive_it() {
    let mut vm = SettingsPageModel::new();
    // The page is editable while the first load is in flight.
    vm.reduce(PageIntent::Edit(SettingsEdit::DefaultProtonPath(
        "/user/typed".to_owned(),
    )));
    let mut snap = snapshot();
    snap.default_proton_path = "/loaded".to_owned();
    snap.last_used_profile = "game".to_owned();
    vm.reduce(PageIntent::Loaded(snap));
    assert_eq!(vm.draft().default_proton_path, "/user/typed");
    assert_eq!(vm.snapshot().default_proton_path, "/loaded");
}

#[test]
fn a_key_typed_during_its_save_survives_the_success() {
    let mut vm = loaded_vm();
    vm.reduce(PageIntent::Edit(SettingsEdit::SteamKey(Secret::new(
        "first",
    ))));
    let _ = vm.reduce(PageIntent::SaveSteamKey);
    vm.reduce(PageIntent::Edit(SettingsEdit::SteamKey(Secret::new(
        "replacement",
    ))));
    vm.reduce(PageIntent::SteamKeyFinished(Ok(true), Secret::new("first")));
    assert_eq!(vm.draft().steamgriddb_key.expose(), "replacement");
}

#[test]
fn coalesced_persistent_failures_terminate_as_failed() {
    let mut vm = loaded_vm();
    let first = vm.reduce(PageIntent::Edit(SettingsEdit::AutoLoad(true)));
    let (section, first_id) = save_effect(&first);
    let second = vm.reduce(PageIntent::Edit(SettingsEdit::DefaultProtonPath(
        "/opt/proton".to_owned(),
    )));
    let (_, second_id) = save_effect(&second);
    // The writer answers both waiters with the same failure: the stale
    // one recovers once, the second stale answer must not loop.
    let recovery = vm.reduce(PageIntent::SaveFinished {
        section,
        id: first_id,
        result: Err(ServiceError::new(ServiceErrorKind::Io, "disk full")),
    });
    let (_, recovery_id) = save_effect(&recovery);
    let looped = vm.reduce(PageIntent::SaveFinished {
        section,
        id: second_id,
        result: Err(ServiceError::new(ServiceErrorKind::Io, "disk full")),
    });
    assert!(looped.is_empty(), "{looped:?}");
    // The recovery's own failure lands as Failed with Retry available.
    vm.reduce(PageIntent::SaveFinished {
        section,
        id: recovery_id,
        result: Err(ServiceError::new(ServiceErrorKind::Io, "disk full")),
    });
    assert_eq!(
        vm.save_state(section),
        SectionSave::Failed("disk full".to_owned())
    );
}

#[test]
fn action_sections_and_advanced_emit_no_section_save() {
    let mut vm = loaded_vm();
    for section in [
        SettingsSection::ManageLaunchers,
        SettingsSection::StorageHealth,
        SettingsSection::DiagnosticExport,
        SettingsSection::Advanced,
    ] {
        assert!(vm.reduce(PageIntent::RetrySave(section)).is_empty());
    }
}

#[test]
fn section_selection_and_history_restore_agree() {
    let mut vm = loaded_vm();
    vm.reduce(PageIntent::SelectSection(SettingsSection::Appearance));
    assert_eq!(vm.section(), SettingsSection::Appearance);
    vm.reduce(PageIntent::RestoreSection(SettingsSection::Profiles));
    assert_eq!(vm.section(), SettingsSection::Profiles);
    assert_eq!(
        SettingsSection::from_id("appearance"),
        Some(SettingsSection::Appearance)
    );
    assert_eq!(SettingsSection::ALL.len(), 12);
}

#[test]
fn layout_reset_and_recent_clear_are_effects_not_patches() {
    let mut vm = loaded_vm();
    assert_eq!(
        vm.reduce(PageIntent::ResetLayout),
        vec![PageEffect::ResetLayout]
    );
    assert_eq!(
        vm.reduce(PageIntent::ClearRecentFiles),
        vec![PageEffect::ClearRecentFiles]
    );
    vm.reduce(PageIntent::LayoutReset(Ok(())));
    assert!(vm.notice().is_some_and(|n| n.contains("Layout")));
}

#[test]
fn gameid_lookup_saves_and_rebaselines_in_advanced() {
    let mut vm = loaded_vm();
    assert!(!vm.draft().umu_lookup_enabled);
    let effects = vm.reduce(PageIntent::Edit(SettingsEdit::UmuLookup(true)));
    let [PageEffect::SaveSection { section, id, patch }] = effects.as_slice() else {
        panic!("expected one section save");
    };
    assert_eq!(*section, SettingsSection::Advanced);
    assert_eq!(patch.umu_lookup_enabled, Some(true));
    let saved = SettingsSnapshot {
        umu_lookup_enabled: true,
        ..Default::default()
    };
    vm.reduce(PageIntent::SaveFinished {
        section: *section,
        id: *id,
        result: Ok(saved),
    });
    assert!(vm.snapshot().umu_lookup_enabled);
    assert!(vm
        .reduce(PageIntent::Edit(SettingsEdit::UmuLookup(true)))
        .is_empty());
}

#[test]
fn refresh_reloads_recent_files_and_live_lists_without_touching_drafts() {
    use super::super::page_model::RecentFiles;
    let mut vm = SettingsPageModel::new();
    vm.reduce(PageIntent::Loaded(SettingsSnapshot {
        default_launch_method: "proton_run".into(),
        ..snapshot()
    }));
    assert_eq!(
        vm.reduce(PageIntent::Refresh),
        vec![
            PageEffect::LoadRecentFiles,
            PageEffect::LoadLiveData { seq: 1 }
        ]
    );
    let recent = RecentFiles {
        game_paths: vec!["/games/a.exe".into()],
        ..RecentFiles::default()
    };
    assert!(vm
        .reduce(PageIntent::RecentRefreshed(Ok(recent.clone())))
        .is_empty());
    assert_eq!(vm.snapshot().recent_files, recent);
    // Drafts and baselines keep their values: nothing is resaved.
    assert_eq!(vm.draft().default_launch_method, "proton_run");
    assert_eq!(vm.snapshot().default_launch_method, "proton_run");
    assert_eq!(vm.save_state(SettingsSection::General), SectionSave::Idle);
    vm.reduce(PageIntent::RecentRefreshed(Err(ServiceError::new(
        ServiceErrorKind::Io,
        "recent.toml is unreadable",
    ))));
    assert_eq!(vm.notice(), Some("recent.toml is unreadable"));
    assert_eq!(vm.snapshot().recent_files, recent);
}

#[test]
fn live_answers_apply_in_request_order_and_survive_reloads() {
    use super::super::live_lists::{LiveData, ToolDetection};
    let mut vm = loaded_vm();
    assert_eq!(vm.live(), None);
    assert_eq!(
        vm.reduce(PageIntent::LoadLive),
        vec![PageEffect::LoadLiveData { seq: 1 }]
    );
    assert_eq!(
        vm.reduce(PageIntent::LoadLive),
        vec![PageEffect::LoadLiveData { seq: 2 }]
    );
    let newer = LiveData {
        protontricks: Some(ToolDetection::NotFound),
        ..LiveData::default()
    };
    vm.reduce(PageIntent::LiveDataLoaded {
        seq: 2,
        data: newer.clone(),
    });
    // The slower, older answer lands last and is dropped.
    vm.reduce(PageIntent::LiveDataLoaded {
        seq: 1,
        data: LiveData::default(),
    });
    assert_eq!(vm.live(), Some(&newer));
    vm.reduce(PageIntent::Loaded(snapshot()));
    assert_eq!(vm.live(), Some(&newer));
}

#[test]
fn entering_the_proton_or_prefix_sections_refetches_the_live_lists() {
    let mut vm = loaded_vm();
    assert_eq!(
        vm.reduce(PageIntent::SelectSection(SettingsSection::ProtonDefaults)),
        vec![PageEffect::LoadLiveData { seq: 1 }]
    );
    assert_eq!(
        vm.reduce(PageIntent::RestoreSection(SettingsSection::PrefixDeps)),
        vec![PageEffect::LoadLiveData { seq: 2 }]
    );
    assert!(vm
        .reduce(PageIntent::SelectSection(SettingsSection::Appearance))
        .is_empty());
}

#[test]
fn merging_keeps_the_newest_value_of_each_field() {
    let mut patch = SettingsPatch {
        default_proton_path: Some("/old".to_owned()),
        auto_load_last_profile: Some(true),
        ..Default::default()
    };
    patch.merge(SettingsPatch {
        default_proton_path: Some("/new".to_owned()),
        ..Default::default()
    });
    assert_eq!(patch.default_proton_path.as_deref(), Some("/new"));
    assert_eq!(patch.auto_load_last_profile, Some(true));
}

/// Every field is listed without `..Default::default()`, so a new
/// `SettingsPatch` field fails to compile here until it is added, and
/// the assertion fails if `merge` then drops it.
#[test]
fn merging_a_full_patch_into_an_empty_one_keeps_every_field() {
    use super::super::page::{
        ContrastChoice, ControllerChoice, DensityChoice, MotionChoice, RunnerChoice,
    };
    use super::super::LogFilter;

    let full = SettingsPatch {
        auto_load_last_profile: Some(true),
        default_proton_path: Some("/proton".to_owned()),
        default_launch_method: Some("proton_run".to_owned()),
        default_bundled_preset_id: Some("preset".to_owned()),
        default_trainer_loading_mode: Some("copy_to_prefix".to_owned()),
        runner: Some(RunnerChoice::Umu),
        umu_lookup_enabled: Some(true),
        proton_provider: Some("ge".to_owned()),
        proton_install_root: Some("/root".to_owned()),
        proton_include_prereleases: Some(true),
        proton_auto_suggest: Some(false),
        proton_binary_path: Some("/bin/proton".to_owned()),
        ui_scale: Some(1.25),
        density: Some(DensityChoice::Compact),
        renderer: Some(RendererChoice::Vulkan),
        log_filter: Some(LogFilter::Debug),
        console_collapsed_default: Some(true),
        recent_files_limit: Some(20),
        contrast: Some(ContrastChoice::On),
        motion: Some(MotionChoice::Reduced),
        controller: Some(ControllerChoice::On),
        protontricks_path: Some("/bin/protontricks".to_owned()),
        auto_install_prefix_deps: Some(true),
        profiles_directory: Some("/profiles".to_owned()),
        config_history_max: Some(30),
    };
    let mut merged = SettingsPatch::default();
    merged.merge(full.clone());
    assert_eq!(merged, full);
}
