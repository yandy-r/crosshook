use super::*;

fn load(vm: &mut RuntimeServices, snapshot: Snapshot) {
    let [Effect::Load(id)] = vm.reduce(Intent::Reload)[..] else {
        panic!("expected snapshot request");
    };
    vm.reduce(Intent::Loaded(id, Ok(snapshot)));
}

#[test]
fn manual_refresh_waits_for_bootstrap_and_deduplicates_clicks() {
    let mut vm = RuntimeServices::default();
    load(
        &mut vm,
        Snapshot {
            startup_refreshing: true,
            ..Snapshot::default()
        },
    );
    assert!(vm.reduce(Intent::Refresh).is_empty());
    load(&mut vm, Snapshot::default());
    assert_eq!(vm.reduce(Intent::Refresh), vec![Effect::Refresh]);
    assert!(vm.reduce(Intent::Refresh).is_empty());
    let offline = ServiceError::new(
        crate::ServiceErrorKind::Unavailable,
        "Offline mode is enabled",
    );
    assert!(matches!(
        vm.reduce(Intent::Refreshed(Err(offline.clone())))[..],
        [Effect::Load(_)]
    ));
    assert_eq!(vm.refresh_result, Some(Err(offline)));
    assert!(vm.can_refresh());
}

#[test]
fn clearing_requires_the_current_confirmed_counts_and_disables_duplicate_clears() {
    let mut vm = RuntimeServices::default();
    let counts = CacheCounts {
        hits: 2,
        misses: 3,
        errors: 1,
    };
    assert_eq!(vm.clearable_counts(), None);
    load(
        &mut vm,
        Snapshot {
            cache: Some(counts),
            ..Snapshot::default()
        },
    );
    assert_eq!(vm.clearable_counts(), Some(counts));
    assert!(vm
        .reduce(Intent::ClearConfirmed(CacheCounts::default()))
        .is_empty());
    assert_eq!(
        vm.reduce(Intent::ClearConfirmed(counts)),
        vec![Effect::Clear(counts)]
    );
    assert!(vm.reduce(Intent::ClearConfirmed(counts)).is_empty());
    assert!(matches!(
        vm.reduce(Intent::Cleared(Ok(6)))[..],
        [Effect::Load(_)]
    ));
    assert_eq!(vm.clearable_counts(), None);
}

#[test]
fn a_late_snapshot_cannot_restore_an_old_portal_state() {
    let mut vm = RuntimeServices::default();
    let [Effect::Load(stale)] = vm.reduce(Intent::Reload)[..] else {
        panic!("load")
    };
    load(
        &mut vm,
        Snapshot {
            background: BackgroundProtection::Granted,
            ..Snapshot::default()
        },
    );
    vm.reduce(Intent::Loaded(stale, Ok(Snapshot::default())));
    assert_eq!(
        vm.snapshot.unwrap().background,
        BackgroundProtection::Granted
    );
}

#[test]
fn profile_changes_and_refresh_discard_outdated_coverage() {
    let mut vm = RuntimeServices::default();
    let state = Snapshot {
        profiles: vec!["Game".to_owned()],
        ..Snapshot::default()
    };
    load(&mut vm, state.clone());
    vm.reduce(Intent::Select(Some("Game".to_owned())));
    let [Effect::Check { request, .. }] = vm.reduce(Intent::Check)[..] else {
        panic!("check")
    };

    let [Effect::Load(id)] = vm.reduce(Intent::CoverageChanged)[..] else {
        panic!("reload")
    };
    vm.reduce(Intent::Loaded(id, Ok(Snapshot::default())));
    vm.reduce(Intent::Checked(
        request,
        Ok(vec![("Game".to_owned(), Coverage::Missing)]),
    ));
    assert!(!vm.checking);
    assert_eq!(vm.selected, None);
    assert_eq!(vm.coverage_result, None);

    load(&mut vm, state);
    let [Effect::Check { request, .. }] = vm.reduce(Intent::Check)[..] else {
        panic!("check")
    };
    vm.reduce(Intent::Checked(
        request,
        Ok(vec![("Game".to_owned(), Coverage::Missing)]),
    ));
    assert!(vm.coverage_result.is_some());
    vm.reduce(Intent::Refreshed(Ok(RefreshResult {
        refreshed: true,
        checked_at: "now".to_owned(),
    })));
    assert_eq!(vm.coverage_result, None);
}
