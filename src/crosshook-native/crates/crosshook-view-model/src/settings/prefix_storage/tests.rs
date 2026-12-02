use super::*;
use crate::testing::Script;

fn target(kind: CleanupKind, path: &str, bytes: u64) -> CleanupTarget {
    CleanupTarget {
        kind,
        prefix_path: match kind {
            CleanupKind::OrphanPrefix => path.into(),
            CleanupKind::StaleStagedTrainer => path.rsplit_once('/').map_or("/", |(p, _)| p).into(),
        },
        target_path: path.into(),
        display: path.into(),
        bytes,
    }
}

fn prefix(path: &str, bytes: u64, orphan: bool) -> PrefixRow {
    PrefixRow {
        path: path.into(),
        display: path.into(),
        total_bytes: bytes,
        staged_bytes: 0,
        is_orphan: orphan,
        profiles: Vec::new(),
        stale_count: 0,
    }
}

fn scan() -> StorageScan {
    StorageScan {
        scanned_at: "2026-12-01T00:00:00Z".into(),
        prefixes: vec![
            prefix("/small", 10, false),
            prefix("/big", 300, true),
            prefix("/mid", 50, false),
        ],
        targets: vec![
            target(CleanupKind::StaleStagedTrainer, "/mid/t", 20),
            target(CleanupKind::OrphanPrefix, "/big", 300),
        ],
        inventory_incomplete: false,
    }
}

fn scanned() -> Script<PrefixStorageModel> {
    Script::new(PrefixStorageModel::new())
        .step(StorageIntent::Scan, [StorageEffect::Scan])
        .step(StorageIntent::Scanned(Ok(scan())), [])
}

#[test]
fn mount_loads_history_once() {
    let _ = Script::new(PrefixStorageModel::new())
        .step(StorageIntent::Mount, [StorageEffect::LoadHistory])
        .step(StorageIntent::Mount, [])
        .assert_state(|vm| assert_eq!(vm.history(), &History::Loading))
        .step(StorageIntent::HistoryLoaded(Ok(History::Unavailable)), [])
        .assert_state(|vm| assert!(!vm.records_history()));
}

#[test]
fn scan_is_exclusive_and_cancellable() {
    let _ = Script::new(PrefixStorageModel::new())
        .step(StorageIntent::Scan, [StorageEffect::Scan])
        .step(StorageIntent::Scan, [])
        .assert_state(|vm| assert!(vm.is_busy()))
        .step(StorageIntent::CancelScan, [StorageEffect::CancelScan])
        .step(StorageIntent::CancelScan, [])
        .assert_state(|vm| assert_eq!(vm.phase(), ScanPhase::Cancelling))
        .step(
            StorageIntent::Scanned(Err(ServiceError::new(
                ServiceErrorKind::Cancelled,
                "cancelled",
            ))),
            [],
        )
        .assert_state(|vm| {
            assert_eq!(vm.phase(), ScanPhase::Idle);
            assert_eq!(vm.notice(), Some("Scan cancelled."));
            assert!(vm.error().is_none());
            assert!(vm.scan().is_none());
        });
}

#[test]
fn prefixes_sort_by_size_both_ways_and_totals_sum_targets() {
    let _ = scanned()
        .assert_state(|vm| {
            let rows = vm.sorted_prefixes();
            let order: Vec<&str> = rows.iter().map(|p| p.path.as_str()).collect();
            assert_eq!(order, ["/big", "/mid", "/small"]);
            assert_eq!(vm.reclaimable_bytes(), 320);
            assert_eq!(vm.targets()[0].target_path, "/big");
        })
        .step(StorageIntent::ToggleSizeOrder, [])
        .assert_state(|vm| {
            let rows = vm.sorted_prefixes();
            let order: Vec<&str> = rows.iter().map(|p| p.path.as_str()).collect();
            assert_eq!(order, ["/small", "/mid", "/big"]);
        });
}

#[test]
fn selection_and_its_total_track_toggles_and_ignore_unknown_paths() {
    let _ = scanned()
        .step(StorageIntent::ToggleTarget("/mid/t".into()), [])
        .step(StorageIntent::ToggleTarget("/not/scanned".into()), [])
        .assert_state(|vm| {
            assert!(vm.is_selected("/mid/t"));
            assert!(!vm.is_selected("/not/scanned"));
            assert_eq!(vm.selected_bytes(), 20);
        })
        .step(StorageIntent::SelectAll, [])
        .assert_state(|vm| assert_eq!(vm.selected_bytes(), 320))
        .step(StorageIntent::ToggleTarget("/big".into()), [])
        .assert_state(|vm| assert_eq!(vm.selected_bytes(), 20))
        .step(StorageIntent::ClearSelection, [])
        .assert_state(|vm| assert_eq!(vm.selected_bytes(), 0));
}

#[test]
fn cleanup_never_runs_without_an_explicit_confirm_listing_every_target() {
    let _ = scanned()
        // Nothing selected: no confirm.
        .step(StorageIntent::RequestCleanup, [])
        .assert_state(|vm| assert!(vm.confirm().is_none()))
        .step(StorageIntent::SelectAll, [])
        .step(StorageIntent::RequestCleanup, [])
        .assert_state(|vm| {
            let confirm = vm.confirm().expect("confirm open");
            let paths: Vec<&str> = confirm
                .targets
                .iter()
                .map(|t| t.target_path.as_str())
                .collect();
            assert_eq!(paths, ["/big", "/mid/t"]);
            assert_eq!(confirm.total_bytes, 320);
        })
        // Declining deletes nothing.
        .step(StorageIntent::AnswerCleanup(false), [])
        .assert_state(|vm| assert!(vm.confirm().is_none()))
        // A stray answer with no confirm open does nothing.
        .step(StorageIntent::AnswerCleanup(true), []);
}

#[test]
fn confirmed_cleanup_reports_the_outcome_then_rescans_and_reloads_history() {
    let outcome = CleanupOutcome {
        deleted: 1,
        reclaimed_bytes: 300,
        skipped: vec![CleanupSkip {
            display: "/mid/t".into(),
            reason: "changed since scan".into(),
        }],
    };
    let _ = scanned()
        .step(StorageIntent::SelectAll, [])
        .step(StorageIntent::RequestCleanup, [])
        .step(
            StorageIntent::AnswerCleanup(true),
            [StorageEffect::Cleanup(vec![
                target(CleanupKind::OrphanPrefix, "/big", 300),
                target(CleanupKind::StaleStagedTrainer, "/mid/t", 20),
            ])],
        )
        .assert_state(|vm| assert!(vm.is_cleaning()))
        .step(StorageIntent::Scan, [])
        .step(
            StorageIntent::CleanedUp(Ok(outcome.clone())),
            [StorageEffect::Scan, StorageEffect::LoadHistory],
        )
        .assert_state(|vm| {
            assert_eq!(vm.outcome(), Some(&outcome));
            assert_eq!(vm.selected_bytes(), 0);
        });
}

#[test]
fn cleanup_error_is_shown_and_a_rescan_drops_vanished_selections() {
    let mut smaller = scan();
    smaller.targets.retain(|t| t.target_path == "/mid/t");
    let _ = scanned()
        .step(StorageIntent::SelectAll, [])
        .step(StorageIntent::RequestCleanup, [])
        .step(
            StorageIntent::AnswerCleanup(true),
            [StorageEffect::Cleanup(vec![
                target(CleanupKind::OrphanPrefix, "/big", 300),
                target(CleanupKind::StaleStagedTrainer, "/mid/t", 20),
            ])],
        )
        .step(
            StorageIntent::CleanedUp(Err(ServiceError::new(ServiceErrorKind::Io, "disk"))),
            [],
        )
        .assert_state(|vm| assert_eq!(vm.error(), Some("disk")))
        .step(StorageIntent::Scan, [StorageEffect::Scan])
        .step(StorageIntent::Scanned(Ok(smaller)), [])
        .assert_state(|vm| {
            assert!(vm.is_selected("/mid/t"));
            assert!(!vm.is_selected("/big"));
            assert!(vm.error().is_none());
        });
}

#[test]
fn confirm_warns_when_history_is_not_recorded() {
    let _ = scanned()
        .step(StorageIntent::HistoryLoaded(Ok(History::Unavailable)), [])
        .step(StorageIntent::SelectAll, [])
        .step(StorageIntent::RequestCleanup, [])
        .assert_state(|vm| assert!(!vm.confirm().unwrap().records_history));
}

#[test]
fn select_all_takes_the_largest_up_to_the_cap_and_more_cannot_be_confirmed() {
    let mut many = scan();
    many.targets = (0..=MAX_CLEANUP_TARGETS)
        .map(|i| {
            target(
                CleanupKind::StaleStagedTrainer,
                &format!("/t{i}/x"),
                i as u64 + 1,
            )
        })
        .collect();
    let _ = Script::new(PrefixStorageModel::new())
        .step(StorageIntent::Scan, [StorageEffect::Scan])
        .step(StorageIntent::Scanned(Ok(many)), [])
        .step(StorageIntent::SelectAll, [])
        .assert_state(|vm| {
            assert_eq!(vm.selected_targets().len(), MAX_CLEANUP_TARGETS);
            assert!(!vm.is_selected("/t0/x"), "the smallest is left out");
            assert!(vm.can_request_cleanup());
        })
        .step(StorageIntent::ToggleTarget("/t0/x".into()), [])
        .assert_state(|vm| {
            assert!(vm.selection_too_large());
            assert!(!vm.can_request_cleanup());
        })
        .step(StorageIntent::RequestCleanup, [])
        .assert_state(|vm| assert!(vm.confirm().is_none()))
        .step(StorageIntent::ToggleTarget("/t0/x".into()), [])
        .step(StorageIntent::RequestCleanup, [])
        .assert_state(|vm| {
            assert_eq!(vm.confirm().unwrap().targets.len(), MAX_CLEANUP_TARGETS);
        });
}

#[test]
fn stale_trainers_inside_an_orphan_are_counted_once_and_covered_when_it_is_selected() {
    let nested = StorageScan {
        targets: vec![
            target(CleanupKind::OrphanPrefix, "/o", 1000),
            target(CleanupKind::StaleStagedTrainer, "/o/t", 200),
            target(CleanupKind::StaleStagedTrainer, "/a/t", 50),
        ],
        ..scan()
    };
    let _ = Script::new(PrefixStorageModel::new())
        .step(StorageIntent::Scan, [StorageEffect::Scan])
        .step(StorageIntent::Scanned(Ok(nested)), [])
        .assert_state(|vm| assert_eq!(vm.reclaimable_bytes(), 1050))
        .step(StorageIntent::ToggleTarget("/o/t".into()), [])
        .assert_state(|vm| assert_eq!(vm.selected_bytes(), 200, "alone it counts"))
        .step(StorageIntent::SelectAll, [])
        .step(StorageIntent::RequestCleanup, [])
        .assert_state(|vm| {
            let confirm = vm.confirm().unwrap();
            let paths: Vec<&str> = confirm
                .targets
                .iter()
                .map(|t| t.target_path.as_str())
                .collect();
            assert_eq!(
                paths,
                ["/o", "/a/t"],
                "the nested trainer goes with its orphan"
            );
            assert_eq!(confirm.total_bytes, 1050);
        });
}

#[test]
fn a_successful_cleanup_drops_the_old_scan_until_the_rescan() {
    let _ = scanned()
        .step(StorageIntent::SelectAll, [])
        .step(StorageIntent::RequestCleanup, [])
        .step(
            StorageIntent::AnswerCleanup(true),
            [StorageEffect::Cleanup(vec![
                target(CleanupKind::OrphanPrefix, "/big", 300),
                target(CleanupKind::StaleStagedTrainer, "/mid/t", 20),
            ])],
        )
        .step(
            StorageIntent::CleanedUp(Ok(CleanupOutcome::default())),
            [StorageEffect::Scan, StorageEffect::LoadHistory],
        )
        .assert_state(|vm| {
            assert!(vm.scan().is_none());
            assert!(vm.sorted_prefixes().is_empty());
        })
        .step(StorageIntent::CancelScan, [StorageEffect::CancelScan])
        .step(
            StorageIntent::Scanned(Err(ServiceError::new(ServiceErrorKind::Cancelled, "c"))),
            [],
        )
        .assert_state(|vm| assert!(vm.targets().is_empty(), "no deleted paths to pick"));
}

#[test]
fn history_is_recorded_only_once_read_and_a_scan_waits_for_an_open_confirm() {
    let _ = scanned()
        .assert_state(|vm| assert!(!vm.records_history(), "unknown until read"))
        .step(
            StorageIntent::HistoryLoaded(Ok(History::Rows(Vec::new()))),
            [],
        )
        .assert_state(|vm| assert!(vm.records_history()))
        .step(StorageIntent::SelectAll, [])
        .step(StorageIntent::RequestCleanup, [])
        .step(StorageIntent::Scan, []);
}
