use std::collections::HashMap;
use std::sync::Arc;

use super::table::{compare, locale_cmp, version_label, version_rank, visible};
use super::*;
use crate::testing::Script;
use crate::{ServiceError, ServiceErrorKind, ViewModel};

/// The first mount's reads.
const MOUNT: [HealthEffect; 5] = [
    HealthEffect::LoadCached,
    HealthEffect::LoadStartup,
    HealthEffect::LoadOfflineCached,
    HealthEffect::LoadStartupOffline,
    HealthEffect::LoadStartupVersionScan,
];

fn report(name: &str, status: Status, issues: usize) -> Report {
    Report {
        name: name.to_owned(),
        status,
        launch_method: "proton_run".to_owned(),
        issues: vec![Issue::default(); issues],
        checked_at: "2026-12-01T00:00:00Z".to_owned(),
        metadata: Some(Metadata::default()),
        offline: None,
    }
}

fn with_meta(mut report: Report, edit: impl FnOnce(&mut Metadata)) -> Report {
    edit(report.metadata.get_or_insert_with(Metadata::default));
    report
}

/// The parity fixture: the order each Classic sort produces was worked out from
/// `useHealthDashboardState.ts` by hand.
fn fixture() -> Vec<Report> {
    vec![
        with_meta(report("bravo", Status::Stale, 2), |m| {
            m.last_success = Some("2026-11-02T00:00:00Z".into());
            m.failure_count_30d = 3;
            m.version_status = Some("game_updated".into());
        }),
        with_meta(report("Alpha", Status::Broken, 1), |m| {
            m.failure_count_30d = 1;
            m.version_status = Some("matched".into());
        }),
        with_meta(report("charlie", Status::Healthy, 0), |m| {
            m.is_favorite = true;
            m.last_success = Some("2026-11-20T00:00:00Z".into());
        }),
        Report {
            launch_method: "native".into(),
            metadata: None,
            ..report("delta", Status::Broken, 4)
        },
        with_meta(report("alpha", Status::Healthy, 0), |m| {
            m.version_status = Some("both_changed".into());
        }),
    ]
}

fn names<R: std::borrow::Borrow<Report>>(reports: &[R], order: &[usize]) -> Vec<String> {
    order
        .iter()
        .map(|&i| reports[i].borrow().name.clone())
        .collect()
}

fn sorted(field: SortField, direction: SortDirection) -> Vec<String> {
    let rows = fixture();
    let order = visible(
        &rows,
        StatusFilter::All,
        "",
        Sort { field, direction },
        &HashMap::new(),
    );
    names(&rows, &order)
}

#[test]
fn default_sort_is_status_descending_with_favorites_pinned() {
    assert_eq!(
        Sort::default(),
        Sort {
            field: SortField::Status,
            direction: SortDirection::Descending
        }
    );
    assert_eq!(
        sorted(SortField::Status, SortDirection::Descending),
        ["charlie", "delta", "Alpha", "bravo", "alpha"]
    );
    assert_eq!(
        sorted(SortField::Status, SortDirection::Ascending),
        ["charlie", "alpha", "bravo", "Alpha", "delta"]
    );
}

#[test]
fn every_column_sorts_like_classic() {
    use SortDirection::{Ascending as Asc, Descending as Desc};
    assert_eq!(
        sorted(SortField::Name, Asc),
        ["charlie", "alpha", "Alpha", "bravo", "delta"]
    );
    assert_eq!(
        sorted(SortField::Name, Desc),
        ["charlie", "delta", "bravo", "Alpha", "alpha"]
    );
    assert_eq!(
        sorted(SortField::Issues, Asc),
        ["charlie", "alpha", "Alpha", "bravo", "delta"]
    );
    // Null last-success sorts as "" (first ascending); ties keep input order.
    assert_eq!(
        sorted(SortField::LastSuccess, Asc),
        ["charlie", "Alpha", "delta", "alpha", "bravo"]
    );
    assert_eq!(
        sorted(SortField::LaunchMethod, Asc),
        ["charlie", "delta", "bravo", "Alpha", "alpha"]
    );
    assert_eq!(
        sorted(SortField::Failures, Desc),
        ["charlie", "bravo", "Alpha", "delta", "alpha"]
    );
    assert_eq!(
        sorted(SortField::Favorite, Asc),
        ["charlie", "bravo", "Alpha", "delta", "alpha"]
    );
    assert_eq!(
        sorted(SortField::VersionStatus, Desc),
        ["charlie", "alpha", "bravo", "Alpha", "delta"]
    );
}

#[test]
fn filter_and_search_match_classic() {
    let rows = fixture();
    let sort = Sort::default();
    let broken = visible(
        &rows,
        StatusFilter::Only(Status::Broken),
        "",
        sort,
        &HashMap::new(),
    );
    assert_eq!(names(&rows, &broken), ["delta", "Alpha"]);
    let search = visible(&rows, StatusFilter::All, "  ALP ", sort, &HashMap::new());
    assert_eq!(names(&rows, &search), ["Alpha", "alpha"]);
    let both = visible(
        &rows,
        StatusFilter::Only(Status::Healthy),
        "alp",
        sort,
        &HashMap::new(),
    );
    assert_eq!(names(&rows, &both), ["alpha"]);
    assert!(visible(&rows, StatusFilter::All, "zzz", sort, &HashMap::new()).is_empty());
}

#[test]
fn search_folds_names_like_the_query() {
    // A final sigma lowercases to ς in a whole string but σ on its own.
    let rows = [Report {
        name: "ΟΣ".into(),
        ..Report::default()
    }];
    let found = visible(
        &rows,
        StatusFilter::All,
        "ΟΣ",
        Sort::default(),
        &HashMap::new(),
    );
    assert_eq!(found, [0]);
    assert!(super::table::matches(&rows[0], StatusFilter::All, "ΟΣ"));
}

#[test]
fn sort_toggles_like_classic_handle_sort() {
    let sort = Sort::default().toggled(SortField::Status);
    assert_eq!(sort.direction, SortDirection::Ascending);
    let sort = sort.toggled(SortField::Name);
    assert_eq!(
        (sort.field, sort.direction),
        (SortField::Name, SortDirection::Ascending)
    );
    assert_eq!(
        sort.toggled(SortField::Name).direction,
        SortDirection::Descending
    );
}

#[test]
fn version_status_ranks_and_labels() {
    assert_eq!(version_rank(Some("both_changed")), 3);
    assert_eq!(version_rank(Some("trainer_changed")), 2);
    assert_eq!(version_rank(None), -1);
    assert_eq!(version_rank(Some("bogus")), -1);
    assert_eq!(version_label(None), "Untracked");
    assert_eq!(version_label(Some("update_in_progress")), "Updating");
}

#[test]
fn locale_cmp_folds_case_with_lowercase_first() {
    use std::cmp::Ordering::*;
    assert_eq!(locale_cmp("alpha", "Bravo"), Less);
    assert_eq!(locale_cmp("a", "A"), Less);
    assert_eq!(locale_cmp("Zeta", "alpha"), Greater);
    assert_eq!(locale_cmp("same", "same"), Equal);
    let rows = fixture();
    let favorite_first = compare(&rows[2], &rows[0], Sort::default());
    assert_eq!(favorite_first, Less);
}

fn summary(reports: Vec<Report>) -> Summary {
    let mut summary = Summary {
        profiles: Arc::new(reports.into_iter().map(Arc::new).collect()),
        validated_at: "2026-12-02T00:00:00Z".into(),
        ..Summary::default()
    };
    summary.recount();
    summary
}

fn failed() -> ServiceError {
    ServiceError::new(ServiceErrorKind::Internal, "boom")
}

#[test]
fn first_paint_uses_the_startup_batch_and_hides_the_sentinel() {
    let startup = summary(vec![
        report("one", Status::Healthy, 0),
        report(UNKNOWN_PROFILE, Status::Broken, 1),
    ]);
    let vm = Script::new(HealthDashboard::default())
        .step(HealthIntent::Mount, MOUNT)
        .step(HealthIntent::StartupLoaded(Ok(StartupHealth::Pending)), [])
        .step(HealthIntent::StartupFinished, [HealthEffect::LoadStartup])
        // The startup batch paints, then a quiet refresh runs (the page may mount
        // long after startup).
        .step(
            HealthIntent::StartupLoaded(Ok(StartupHealth::Complete(startup))),
            [HealthEffect::Batch { seq: 1 }],
        )
        .step(HealthIntent::StartupFinished, [])
        .into_inner();
    assert_eq!(vm.rows().len(), 1);
    assert!(vm.has_unknown_profile());
    assert_eq!(vm.summary().map(|s| s.total), Some(2));
    assert!(!vm.loading());
}

#[test]
fn a_failed_or_skipped_startup_batch_falls_back_to_a_live_scan() {
    let _ = Script::new(HealthDashboard::default())
        .step(HealthIntent::Mount, MOUNT)
        .step(
            HealthIntent::StartupLoaded(Ok(StartupHealth::Unavailable)),
            [HealthEffect::Batch { seq: 1 }],
        )
        .assert_state(|vm| assert!(vm.loading()))
        // A late startup read never overrides the live scan.
        .step(HealthIntent::StartupLoaded(Err(failed())), [])
        .step(
            HealthIntent::BatchLoaded {
                seq: 1,
                result: Ok(summary(vec![report("one", Status::Stale, 1)])),
            },
            [],
        )
        .assert_state(|vm| {
            assert!(!vm.loading());
            assert_eq!(vm.summary().map(|s| s.stale), Some(1));
        });
}

#[test]
fn an_unavailable_metadata_store_degrades_the_page() {
    let _ = Script::new(HealthDashboard::default())
        .step(
            HealthIntent::CachedLoaded(Err(ServiceError::new(
                ServiceErrorKind::Unavailable,
                "metadata store unavailable",
            ))),
            [],
        )
        .assert_state(|vm| assert!(vm.degraded()))
        .step(
            HealthIntent::CachedLoaded(Ok(vec![CachedSnapshot {
                profile_name: "b".into(),
                status: Status::Stale,
                issue_count: 1,
                checked_at: String::new(),
            }])),
            [],
        )
        .assert_state(|vm| {
            assert!(!vm.degraded());
            assert_eq!(vm.cached().len(), 1);
        });
}

#[test]
fn cached_rows_sort_by_status_then_name() {
    let snap = |name: &str, status| CachedSnapshot {
        profile_name: name.into(),
        status,
        ..CachedSnapshot::default()
    };
    let mut vm = HealthDashboard::default();
    vm.reduce(HealthIntent::CachedLoaded(Ok(vec![
        snap("b", Status::Healthy),
        snap("c", Status::Broken),
        snap("a", Status::Healthy),
        snap("d", Status::Stale),
    ])));
    let order: Vec<_> = vm
        .cached_rows()
        .into_iter()
        .map(|r| r.profile_name)
        .collect();
    assert_eq!(order, ["c", "d", "a", "b"]);
}

#[test]
fn recheck_all_announces_its_result_and_only_the_newest_batch_applies() {
    let _ = Script::new(HealthDashboard::default())
        .step(HealthIntent::RecheckAll, [HealthEffect::Batch { seq: 1 }])
        .assert_state(|vm| assert_eq!(vm.announcement(), Some("Checking all profiles...")))
        // A second press while loading does nothing.
        .step(HealthIntent::RecheckAll, [])
        .step(
            HealthIntent::BatchLoaded {
                seq: 1,
                result: Ok(summary(vec![
                    report("a", Status::Broken, 1),
                    report("b", Status::Healthy, 0),
                ])),
            },
            [],
        )
        .assert_state(|vm| {
            assert_eq!(
                vm.announcement(),
                Some("Validation complete. 1 broken, 0 stale, 1 healthy.")
            );
        })
        .step(
            HealthIntent::ProfilesChanged,
            [HealthEffect::Batch { seq: 2 }],
        )
        .step(HealthIntent::RecheckAll, [HealthEffect::Batch { seq: 3 }])
        // The superseded background batch is dropped.
        .step(
            HealthIntent::BatchLoaded {
                seq: 2,
                result: Ok(summary(vec![])),
            },
            [],
        )
        .assert_state(|vm| assert_eq!(vm.rows().len(), 2))
        .step(
            HealthIntent::BatchLoaded {
                seq: 3,
                result: Err(failed()),
            },
            [],
        )
        .assert_state(|vm| {
            assert_eq!(vm.error().map(|e| e.message.as_str()), Some("boom"));
            assert_eq!(vm.announcement(), None);
            // The last summary stays on screen.
            assert_eq!(vm.rows().len(), 2);
        });
}

#[test]
fn profile_changes_coalesce_into_one_trailing_batch() {
    let _ = Script::new(HealthDashboard::default())
        .step(
            HealthIntent::ProfilesChanged,
            [HealthEffect::Batch { seq: 1 }],
        )
        .assert_state(|vm| assert!(!vm.loading()))
        .step(HealthIntent::ProfilesChanged, [])
        .step(HealthIntent::ProfilesChanged, [])
        .step(
            HealthIntent::BatchLoaded {
                seq: 1,
                result: Ok(summary(vec![])),
            },
            [HealthEffect::Batch { seq: 2 }],
        )
        .step(
            HealthIntent::BatchLoaded {
                seq: 2,
                result: Ok(summary(vec![])),
            },
            [],
        );
}

#[test]
fn a_cancelled_batch_is_not_an_error_while_results_are_shown() {
    let _ = Script::new(HealthDashboard::default())
        .step(
            HealthIntent::StartupLoaded(Ok(StartupHealth::Complete(summary(fixture())))),
            [HealthEffect::Batch { seq: 1 }],
        )
        .step(HealthIntent::RecheckAll, [HealthEffect::Batch { seq: 2 }])
        .step(
            HealthIntent::BatchLoaded {
                seq: 2,
                result: Err(ServiceError::new(ServiceErrorKind::Cancelled, "cancelled")),
            },
            [],
        )
        .assert_state(|vm| {
            assert!(vm.error().is_none());
            assert!(!vm.loading());
            assert_eq!(vm.announcement(), None);
        });
}

#[test]
fn recheck_one_replaces_its_row_and_recounts() {
    let mut vm = HealthDashboard::default();
    vm.reduce(HealthIntent::StartupLoaded(Ok(StartupHealth::Complete(
        summary(vec![
            report("a", Status::Broken, 2),
            report("b", Status::Healthy, 0),
        ]),
    ))));
    assert_eq!(
        vm.reduce(HealthIntent::Recheck("a".into())),
        [HealthEffect::Single {
            name: "a".into(),
            epoch: 1
        }]
    );
    assert!(vm.is_rechecking("a"));
    // A second press while it runs does nothing.
    assert!(vm.reduce(HealthIntent::Recheck("a".into())).is_empty());
    vm.reduce(HealthIntent::SingleLoaded {
        name: "a".into(),
        epoch: 1,
        result: Ok(Box::new(report("a", Status::Healthy, 0))),
    });
    assert!(!vm.is_rechecking("a"));
    let s = vm.summary().expect("summary");
    assert_eq!((s.healthy, s.broken, s.total), (2, 0, 2));
    assert_eq!(vm.report("a").map(|r| r.issues.len()), Some(0));
    vm.reduce(HealthIntent::Recheck("c".into()));
    vm.reduce(HealthIntent::SingleLoaded {
        name: "c".into(),
        epoch: 1,
        result: Err(failed()),
    });
    assert!(vm.error().is_some());
}

#[test]
fn sort_filter_and_search_update_the_visible_rows() {
    let mut vm = HealthDashboard::default();
    vm.reduce(HealthIntent::StartupLoaded(Ok(StartupHealth::Complete(
        summary(fixture()),
    ))));
    let shown = |vm: &HealthDashboard| names(vm.rows(), vm.visible());
    assert_eq!(shown(&vm), ["charlie", "delta", "Alpha", "bravo", "alpha"]);
    vm.reduce(HealthIntent::SortBy(SortField::Name));
    assert_eq!(shown(&vm), ["charlie", "alpha", "Alpha", "bravo", "delta"]);
    vm.reduce(HealthIntent::Filter(StatusFilter::Only(Status::Broken)));
    assert_eq!(shown(&vm), ["Alpha", "delta"]);
    vm.reduce(HealthIntent::Filter(StatusFilter::All));
    vm.reduce(HealthIntent::Search("ar".into()));
    assert_eq!(shown(&vm), ["charlie"]);
    assert_eq!(vm.query(), "ar");
}

#[test]
fn a_refetch_after_mount_keeps_the_page_and_refreshes_quietly() {
    let mut vm = HealthDashboard::default();
    vm.reduce(HealthIntent::StartupLoaded(Ok(StartupHealth::Complete(
        summary(fixture()),
    ))));
    // The quiet refresh is running: a refetch waits for it, then re-runs once.
    const REFETCH: [HealthEffect; 4] = [
        HealthEffect::LoadCached,
        HealthEffect::LoadOfflineCached,
        HealthEffect::LoadStartupOffline,
        HealthEffect::LoadStartupVersionScan,
    ];
    assert_eq!(vm.reduce(HealthIntent::Mount), REFETCH);
    assert!(!vm.loading());
    assert_eq!(vm.rows().len(), 5);
    assert_eq!(
        vm.reduce(HealthIntent::BatchLoaded {
            seq: 1,
            result: Ok(summary(fixture())),
        }),
        [HealthEffect::Batch { seq: 2 }]
    );
    vm.reduce(HealthIntent::BatchLoaded {
        seq: 2,
        result: Ok(summary(fixture())),
    });
    assert_eq!(
        vm.reduce(HealthIntent::Mount),
        [
            HealthEffect::LoadCached,
            HealthEffect::LoadOfflineCached,
            HealthEffect::LoadStartupOffline,
            HealthEffect::LoadStartupVersionScan,
            HealthEffect::Batch { seq: 3 }
        ]
    );
}

#[test]
fn a_later_success_clears_the_scan_error() {
    let _ = Script::new(HealthDashboard::default())
        .step(HealthIntent::RecheckAll, [HealthEffect::Batch { seq: 1 }])
        .step(
            HealthIntent::BatchLoaded {
                seq: 1,
                result: Err(failed()),
            },
            [],
        )
        .assert_state(|vm| assert!(vm.error().is_some()))
        .step(
            HealthIntent::ProfilesChanged,
            [HealthEffect::Batch { seq: 2 }],
        )
        .step(
            HealthIntent::BatchLoaded {
                seq: 2,
                result: Ok(summary(vec![report("a", Status::Healthy, 0)])),
            },
            [],
        )
        .assert_state(|vm| assert!(vm.error().is_none()))
        .step(
            HealthIntent::Recheck("a".into()),
            [HealthEffect::Single {
                name: "a".into(),
                epoch: 3,
            }],
        );
}

#[test]
fn a_failed_scan_settles_startup_so_an_older_batch_never_lands() {
    let _ = Script::new(HealthDashboard::default())
        .step(HealthIntent::RecheckAll, [HealthEffect::Batch { seq: 1 }])
        .step(
            HealthIntent::BatchLoaded {
                seq: 1,
                result: Err(failed()),
            },
            [],
        )
        .step(HealthIntent::StartupFinished, [])
        .step(
            HealthIntent::StartupLoaded(Ok(StartupHealth::Complete(summary(fixture())))),
            [],
        )
        .assert_state(|vm| assert!(vm.summary().is_none()));
}

#[test]
fn a_cancelled_scan_with_nothing_shown_offers_retry_and_no_announcement() {
    let _ = Script::new(HealthDashboard::default())
        .step(HealthIntent::RecheckAll, [HealthEffect::Batch { seq: 1 }])
        .step(
            HealthIntent::BatchLoaded {
                seq: 1,
                result: Err(ServiceError::new(ServiceErrorKind::Cancelled, "cancelled")),
            },
            [],
        )
        .assert_state(|vm| {
            assert!(vm.error().is_some(), "Retry is offered");
            assert_eq!(vm.announcement(), None);
        });
}

#[test]
fn a_profile_change_during_a_user_scan_reruns_once_after_it() {
    let _ = Script::new(HealthDashboard::default())
        .step(HealthIntent::RecheckAll, [HealthEffect::Batch { seq: 1 }])
        .step(HealthIntent::ProfilesChanged, [])
        .step(
            HealthIntent::BatchLoaded {
                seq: 1,
                result: Ok(summary(vec![])),
            },
            [HealthEffect::Batch { seq: 2 }],
        )
        .assert_state(|vm| assert!(!vm.loading(), "the re-run is quiet"));
}

#[test]
fn a_single_result_without_a_summary_changes_nothing() {
    let mut vm = HealthDashboard::default();
    vm.reduce(HealthIntent::Recheck("a".into()));
    vm.reduce(HealthIntent::SingleLoaded {
        name: "a".into(),
        epoch: 0,
        result: Ok(Box::new(report("a", Status::Healthy, 0))),
    });
    assert!(vm.summary().is_none());
    assert!(vm.rows().is_empty());
}

#[test]
fn a_single_result_superseded_by_a_profile_change_or_batch_is_dropped() {
    let mut vm = HealthDashboard::default();
    vm.reduce(HealthIntent::StartupLoaded(Ok(StartupHealth::Complete(
        summary(vec![report("gone", Status::Broken, 1)]),
    ))));
    vm.reduce(HealthIntent::BatchLoaded {
        seq: 1,
        result: Ok(summary(vec![report("gone", Status::Broken, 1)])),
    });
    vm.reduce(HealthIntent::Recheck("gone".into()));
    // The profile is deleted while its re-check runs; the newer batch drops it.
    assert_eq!(
        vm.reduce(HealthIntent::ProfilesChanged),
        [HealthEffect::Batch { seq: 2 }]
    );
    vm.reduce(HealthIntent::BatchLoaded {
        seq: 2,
        result: Ok(summary(vec![])),
    });
    vm.reduce(HealthIntent::SingleLoaded {
        name: "gone".into(),
        epoch: 1,
        result: Ok(Box::new(report("gone", Status::Healthy, 0))),
    });
    assert!(vm.report("gone").is_none(), "a deleted profile stays gone");
    assert!(!vm.is_rechecking("gone"));
}
