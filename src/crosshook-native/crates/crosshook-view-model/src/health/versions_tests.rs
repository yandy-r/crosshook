use std::sync::Arc;

use super::*;
use crate::testing::Script;
use crate::ViewModel;

fn report(name: &str, favorite: bool) -> Report {
    Report {
        name: name.to_owned(),
        metadata: Some(Metadata {
            is_favorite: favorite,
            ..Metadata::default()
        }),
        ..Report::default()
    }
}

fn loaded(names: &[&str]) -> HealthDashboard {
    let mut summary = Summary {
        profiles: Arc::new(names.iter().map(|n| Arc::new(report(n, false))).collect()),
        ..Summary::default()
    };
    summary.recount();
    let mut vm = HealthDashboard::default();
    vm.reduce(HealthIntent::StartupLoaded(Ok(StartupHealth::Complete(
        summary,
    ))));
    vm.reduce(HealthIntent::BatchLoaded {
        seq: 1,
        result: Ok(vm.summary().cloned().expect("summary")),
    });
    vm
}

#[test]
fn check_all_versions_runs_one_at_a_time_then_rescans() {
    let mut vm = loaded(&["b", "a"]);
    vm.reduce(HealthIntent::SortBy(SortField::Name));
    let _ = Script::new(vm)
        .step(
            HealthIntent::CheckVersions,
            [HealthEffect::CheckVersion { name: "a".into() }],
        )
        .assert_state(|vm| assert_eq!(vm.version_progress(), Some((0, 2))))
        // A second press while it runs does nothing.
        .step(HealthIntent::CheckVersions, [])
        .step(
            checked("a", Some("game_updated")),
            [HealthEffect::CheckVersion { name: "b".into() }],
        )
        .assert_state(|vm| assert_eq!(vm.version_progress(), Some((1, 2))))
        .step(checked("b", None), [HealthEffect::Batch { seq: 2 }])
        .assert_state(|vm| {
            assert_eq!(vm.version_progress(), None);
            assert!(vm.loading());
            assert_eq!(vm.announcement(), None, "no announcement, as in Classic");
        });
}

fn checked(name: &str, status: Option<&str>) -> HealthIntent {
    HealthIntent::VersionChecked {
        name: name.into(),
        status: status.map(str::to_owned),
    }
}

fn version(vm: &HealthDashboard, name: &str) -> Option<String> {
    vm.report(name)
        .and_then(|r| r.metadata.as_ref())
        .and_then(|m| m.version_status.clone())
}

#[test]
fn computed_statuses_show_over_the_stored_snapshot_until_a_profile_change() {
    let mut vm = loaded(&["a", "b"]);
    let stored = vm.summary().cloned().expect("summary");
    vm.reduce(HealthIntent::CheckVersions);
    vm.reduce(checked("a", Some("game_updated")));
    // A failed check keeps the stored status.
    let batch = vm.reduce(checked("b", None));
    assert_eq!(batch, [HealthEffect::Batch { seq: 2 }]);
    // The batch reads the stored snapshot, which the check did not update.
    vm.reduce(HealthIntent::BatchLoaded {
        seq: 2,
        result: Ok(stored.clone()),
    });
    assert_eq!(version(&vm, "a").as_deref(), Some("game_updated"));
    assert_eq!(version(&vm, "b"), None);
    // A profile change or game exit can record a new snapshot: the stored one wins.
    assert_eq!(
        vm.reduce(HealthIntent::ProfilesChanged),
        [HealthEffect::Batch { seq: 3 }]
    );
    vm.reduce(HealthIntent::BatchLoaded {
        seq: 3,
        result: Ok(stored),
    });
    assert_eq!(version(&vm, "a"), None);
}

#[test]
fn a_result_in_flight_across_a_profile_change_is_dropped() {
    let mut vm = loaded(&["a", "b"]);
    let stored = vm.summary().cloned().expect("summary");
    vm.reduce(HealthIntent::CheckVersions);
    // "a" is edited while its check runs: that result is stale, later ones are not.
    vm.reduce(HealthIntent::ProfilesChanged);
    vm.reduce(checked("a", Some("game_updated")));
    let effects = vm.reduce(checked("b", Some("trainer_changed")));
    let [HealthEffect::Batch { seq }] = effects.as_slice() else {
        panic!("the scan ends with a batch: {effects:?}");
    };
    vm.reduce(HealthIntent::BatchLoaded {
        seq: *seq,
        result: Ok(stored),
    });
    assert_eq!(version(&vm, "a"), None);
    assert_eq!(version(&vm, "b").as_deref(), Some("trainer_changed"));
}

#[test]
fn a_failed_stale_check_does_not_drop_the_next_result() {
    let mut vm = loaded(&["a", "b"]);
    let stored = vm.summary().cloned().expect("summary");
    vm.reduce(HealthIntent::CheckVersions);
    vm.reduce(HealthIntent::ProfilesChanged);
    // "a" was deleted while its check ran: the check fails.
    vm.reduce(checked("a", None));
    let effects = vm.reduce(checked("b", Some("trainer_changed")));
    let [HealthEffect::Batch { seq }] = effects.as_slice() else {
        panic!("the scan ends with a batch: {effects:?}");
    };
    vm.reduce(HealthIntent::BatchLoaded {
        seq: *seq,
        result: Ok(stored),
    });
    assert_eq!(version(&vm, "b").as_deref(), Some("trainer_changed"));
}

#[test]
fn check_all_versions_with_nothing_shown_does_nothing() {
    let mut vm = loaded(&["a"]);
    vm.reduce(HealthIntent::Search("zzz".into()));
    assert!(vm.reduce(HealthIntent::CheckVersions).is_empty());
    assert_eq!(vm.version_progress(), None);
}

#[test]
fn a_scan_ending_during_a_user_batch_reruns_once_after_it() {
    let mut vm = loaded(&["a"]);
    assert_eq!(
        vm.reduce(HealthIntent::CheckVersions),
        [HealthEffect::CheckVersion { name: "a".into() }]
    );
    assert_eq!(
        vm.reduce(HealthIntent::RecheckAll),
        [HealthEffect::Batch { seq: 2 }]
    );
    // The scan ends while the user's batch runs: it waits, then one quiet re-run.
    assert!(vm.reduce(checked("a", None)).is_empty());
    assert_eq!(
        vm.reduce(HealthIntent::BatchLoaded {
            seq: 2,
            result: Ok(vm.summary().cloned().expect("summary")),
        }),
        [HealthEffect::Batch { seq: 3 }]
    );
    assert!(!vm.loading(), "the re-run is quiet");
}

#[test]
fn an_unavailable_store_clears_the_cached_snapshots() {
    let mut vm = HealthDashboard::default();
    vm.reduce(HealthIntent::CachedLoaded(Ok(vec![
        CachedSnapshot::default(),
    ])));
    vm.reduce(HealthIntent::CachedLoaded(Err(crate::ServiceError::new(
        crate::ServiceErrorKind::Internal,
        "transient",
    ))));
    assert!(!vm.degraded(), "only an unavailable store degrades");
    assert_eq!(vm.cached().len(), 1);
    vm.reduce(HealthIntent::CachedLoaded(Err(crate::ServiceError::new(
        crate::ServiceErrorKind::Unavailable,
        "off",
    ))));
    assert!(vm.degraded());
    assert!(vm.cached().is_empty());
}

#[test]
fn the_startup_version_scan_is_read_on_mount_and_again_when_it_finishes() {
    let mut vm = loaded(&["a"]);
    assert_eq!(vm.startup_version_scan(), None);
    let _ = Script::new(vm.clone())
        .step(
            HealthIntent::StartupVersionScanLoaded(Ok(StartupVersionScan::Running)),
            [],
        )
        .assert_state(|vm| {
            assert_eq!(
                vm.startup_version_scan()
                    .and_then(StartupVersionScan::caption)
                    .as_deref(),
                Some("Startup version scan running…")
            );
        })
        // The finished event re-reads the report and re-validates in the background.
        .step(
            HealthIntent::StartupVersionScanFinished,
            [
                HealthEffect::LoadStartupVersionScan,
                HealthEffect::Batch { seq: 2 },
            ],
        )
        .step(
            HealthIntent::StartupVersionScanLoaded(Ok(StartupVersionScan::Complete {
                scanned: 4,
                mismatches: 1,
            })),
            [],
        )
        .assert_state(|vm| {
            assert_eq!(
                vm.startup_version_scan()
                    .and_then(StartupVersionScan::caption)
                    .as_deref(),
                Some("Startup version scan: 4 checked, 1 with a game or trainer change.")
            );
        })
        // A failed read keeps the last result.
        .step(
            HealthIntent::StartupVersionScanLoaded(Err(crate::ServiceError::new(
                crate::ServiceErrorKind::Internal,
                "gone",
            ))),
            [],
        )
        .assert_state(|vm| {
            assert!(matches!(
                vm.startup_version_scan(),
                Some(StartupVersionScan::Complete { .. })
            ));
        });

    vm.reduce(HealthIntent::StartupVersionScanLoaded(Ok(
        StartupVersionScan::Complete {
            scanned: 2,
            mismatches: 0,
        },
    )));
    assert_eq!(
        vm.startup_version_scan()
            .and_then(StartupVersionScan::caption)
            .as_deref(),
        Some("Startup version scan: 2 checked, no version changes.")
    );
    assert_eq!(
        StartupVersionScan::Unavailable.caption().as_deref(),
        Some("Startup version scan did not finish.")
    );
    assert_eq!(StartupVersionScan::Skipped.caption(), None);
}

#[test]
fn a_refetch_drops_computed_statuses_that_may_predate_an_acknowledge() {
    let mut vm = loaded(&["a"]);
    let stored = vm.summary().cloned().expect("summary");
    vm.reduce(HealthIntent::CheckVersions);
    vm.reduce(checked("a", Some("game_updated")));
    vm.reduce(HealthIntent::BatchLoaded {
        seq: 2,
        result: Ok(stored.clone()),
    });
    assert_eq!(version(&vm, "a").as_deref(), Some("game_updated"));
    // The user marked it verified elsewhere, then came back: the batch's stored status wins.
    vm.reduce(HealthIntent::Mount);
    vm.reduce(HealthIntent::BatchLoaded {
        seq: 3,
        result: Ok(stored),
    });
    assert_eq!(version(&vm, "a"), None);
}

#[test]
fn a_late_running_answer_never_hides_a_finished_startup_scan() {
    let mut vm = loaded(&["a"]);
    let done = StartupVersionScan::Complete {
        scanned: 1,
        mismatches: 0,
    };
    vm.reduce(HealthIntent::StartupVersionScanLoaded(Ok(done)));
    vm.reduce(HealthIntent::StartupVersionScanLoaded(Ok(
        StartupVersionScan::Running,
    )));
    assert_eq!(vm.startup_version_scan(), Some(done));
}
