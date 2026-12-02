use std::collections::BTreeSet;

use crosshook_app::{AppEvent, ProfileChangeReason, WriteOrigin};
use crosshook_core::profile::GameProfile;

use super::super::{
    AutosaveEffect, AutosaveEvent, AutosaveInstant, AutosaveIntent, AutosavePolicy, AutosaveScope,
    AutosaveSection, AutosaveState, AutosaveStatus, ConflictDetails, ExternalChange,
    ProfileAutosave, ProfileChangeKind, RevisionHash, SaveRequest,
};
use super::external_changes_from_app_event;
use crate::launch::LaunchMethod;
use crate::testing::Script;

#[test]
fn converts_every_profile_change_reason_variant() {
    let cases = [
        (ProfileChangeReason::Saved, ProfileChangeKind::Saved),
        (ProfileChangeReason::Deleted, ProfileChangeKind::Deleted),
        (
            ProfileChangeReason::Renamed { from: "Old".into() },
            ProfileChangeKind::Renamed { from: "Old".into() },
        ),
        (
            ProfileChangeReason::Duplicated,
            ProfileChangeKind::Duplicated,
        ),
        (
            ProfileChangeReason::FavoriteToggled,
            ProfileChangeKind::FavoriteToggled,
        ),
        (
            ProfileChangeReason::RolledBack,
            ProfileChangeKind::RolledBack,
        ),
        (
            ProfileChangeReason::PresetApplied,
            ProfileChangeKind::PresetApplied,
        ),
        (ProfileChangeReason::Imported, ProfileChangeKind::Imported),
        (ProfileChangeReason::Migrated, ProfileChangeKind::Migrated),
    ];

    for (reason, expected) in cases {
        assert_eq!(ProfileChangeKind::from(&reason), expected);
    }
}

#[test]
fn converts_resync_and_profiles_changed_events() {
    let resync = AppEvent::Resync { missed: 3 };
    let out = external_changes_from_app_event(&resync, Some(RevisionHash::new("ignored")));
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].profile_name, None);
    assert_eq!(out[0].reason, ProfileChangeKind::Resync);
    assert_eq!(out[0].revision, None);

    let broadcast = AppEvent::ProfilesChanged {
        reason: ProfileChangeReason::Saved,
        names: Vec::new(),
        origin: Some(WriteOrigin::new(7, 11)),
    };
    let out = external_changes_from_app_event(&broadcast, Some(RevisionHash::new("r1")));
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].profile_name, None);
    assert_eq!(out[0].reason, ProfileChangeKind::Saved);
    assert_eq!(out[0].revision, None);
    assert_eq!(out[0].origin_save_id, None);

    let single = AppEvent::ProfilesChanged {
        reason: ProfileChangeReason::Saved,
        names: vec!["Alpha".into()],
        origin: Some(WriteOrigin::new(7, 11)),
    };
    let out = external_changes_from_app_event(&single, Some(RevisionHash::new("r1")));
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].profile_name.as_deref(), Some("Alpha"));
    assert_eq!(out[0].revision, Some(RevisionHash::new("r1")));
    assert_eq!(
        out[0].origin_save_id.map(|id| (id.mount(), id.seq())),
        Some((7, 11))
    );

    let named = AppEvent::ProfilesChanged {
        reason: ProfileChangeReason::PresetApplied,
        names: vec!["Alpha".into(), "Beta".into()],
        origin: Some(WriteOrigin::new(7, 11)),
    };
    let out = external_changes_from_app_event(&named, Some(RevisionHash::new("r2")));
    assert_eq!(out.len(), 2);
    assert_eq!(out[0].profile_name.as_deref(), Some("Alpha"));
    assert_eq!(out[0].revision, None);
    assert_eq!(out[0].origin_save_id, None);
    assert_eq!(out[1].profile_name.as_deref(), Some("Beta"));
    assert_eq!(out[1].revision, None);
    assert_eq!(out[1].origin_save_id, None);
    assert_eq!(out[0].reason, ProfileChangeKind::PresetApplied);

    let unrelated = AppEvent::HealthScanCompleted {
        total: 1,
        healthy: 1,
        stale: 0,
        broken: 0,
    };
    assert!(external_changes_from_app_event(&unrelated, None).is_empty());
}

fn ms(value: u64) -> AutosaveInstant {
    AutosaveInstant::from_millis(value)
}

fn rev(value: &str) -> RevisionHash {
    RevisionHash::new(value)
}

fn saving_vm() -> (ProfileAutosave, SaveRequest) {
    let mut vm = ProfileAutosave::with_policy(
        AutosaveScope::saved("Alpha", LaunchMethod::ProtonRun),
        Some(rev("base")),
        AutosavePolicy::default(),
    );
    let _ = vm.apply(
        AutosaveEvent::Edit {
            section: AutosaveSection::ProfileDraft,
            revision: rev("draft"),
        },
        ms(0),
    );
    let effects = vm.apply(AutosaveEvent::Tick, ms(350));
    let Some(AutosaveEffect::Save(request)) = effects.into_iter().next() else {
        panic!("expected the debounced save");
    };
    (vm, request)
}

fn change_from_event(request: &SaveRequest, revision: &str, tagged: bool) -> ExternalChange {
    let event = AppEvent::ProfilesChanged {
        reason: ProfileChangeReason::Saved,
        names: vec!["Alpha".into()],
        origin: tagged.then(|| WriteOrigin::from(request.id)),
    };
    let changes = external_changes_from_app_event(&event, Some(rev(revision)));
    assert_eq!(changes.len(), 1);
    changes.into_iter().next().expect("one Alpha change")
}

fn saved_effects(at: u64) -> [AutosaveEffect; 2] {
    [
        AutosaveEffect::ShowStatus(AutosaveStatus::saved()),
        AutosaveEffect::ScheduleTick(ms(at + 3_000)),
    ]
}

#[test]
fn normalized_self_write_event_before_save_succeeded_is_suppressed_by_origin() {
    let (vm, request) = saving_vm();
    let change = change_from_event(&request, "normalized", true);
    let id = request.id;

    let _ = Script::new(vm)
        .step(
            AutosaveIntent::at(ms(360), AutosaveEvent::ExternalChange(change)),
            [],
        )
        .step(
            AutosaveIntent::at(
                ms(370),
                AutosaveEvent::SaveSucceeded {
                    id,
                    committed_rev: rev("normalized"),
                },
            ),
            saved_effects(370),
        )
        .assert_state(|vm| {
            assert_eq!(vm.base_revision(), Some(&rev("normalized")));
            assert!(matches!(vm.state(), AutosaveState::Saved { .. }));
        });
}

#[test]
fn normalized_self_write_event_after_save_succeeded_is_suppressed_by_origin() {
    let (vm, request) = saving_vm();
    let change = change_from_event(&request, "normalized", true);
    let id = request.id;

    let _ = Script::new(vm)
        .step(
            AutosaveIntent::at(
                ms(360),
                AutosaveEvent::SaveSucceeded {
                    id,
                    committed_rev: rev("normalized"),
                },
            ),
            saved_effects(360),
        )
        .step(
            AutosaveIntent::at(ms(370), AutosaveEvent::ExternalChange(change)),
            [],
        )
        .assert_state(|vm| {
            assert_eq!(vm.base_revision(), Some(&rev("normalized")));
            assert!(matches!(vm.state(), AutosaveState::Saved { .. }));
        });
}

#[test]
fn concurrent_untagged_external_write_with_the_same_draft_hash_conflicts() {
    let (vm, request) = saving_vm();
    let change = change_from_event(&request, "draft", false);
    let details = ConflictDetails {
        profile_name: "Alpha".to_owned(),
        local: request.revision.clone(),
        remote: Some(request.revision.clone()),
        sections: BTreeSet::from([AutosaveSection::ProfileDraft]),
        reason: ProfileChangeKind::Saved,
    };

    let _ = Script::new(vm)
        .step(
            AutosaveIntent::at(ms(360), AutosaveEvent::ExternalChange(change)),
            [
                AutosaveEffect::ShowStatus(AutosaveStatus::conflict()),
                AutosaveEffect::ShowConflict(details),
            ],
        )
        .assert_state(|vm| assert!(matches!(vm.state(), AutosaveState::Conflict { .. })));
}

#[test]
fn builds_scope_from_core_profile_launch_method() {
    let mut profile = GameProfile::default();
    profile.game.executable_path = "/games/foo/game.exe".into();
    let scope = AutosaveScope::from_profile("Foo", "Foo", true, &profile);
    assert_eq!(scope.launch_method, LaunchMethod::ProtonRun);
    assert!(scope.can_autosave());

    profile.steam.enabled = true;
    let scope = AutosaveScope::from_profile("Foo", "Foo", true, &profile);
    assert_eq!(scope.launch_method, LaunchMethod::SteamApplaunch);

    profile.steam.enabled = false;
    profile.game.executable_path = "/usr/bin/native_game".into();
    let scope = AutosaveScope::from_profile("Foo", "Foo", true, &profile);
    assert_eq!(scope.launch_method, LaunchMethod::Native);
}
