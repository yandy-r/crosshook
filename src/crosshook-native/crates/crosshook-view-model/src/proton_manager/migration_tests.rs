use super::migration::*;
use super::*;
use crate::testing::Script;
use crate::{ServiceError, ServiceErrorKind};

use ProtonManagerEffect as E;
use ProtonManagerIntent as I;

fn m(intent: MigrationIntent) -> ProtonManagerIntent {
    I::Migration(intent)
}

fn fx(effect: MigrationEffect) -> ProtonManagerEffect {
    E::Migration(effect)
}

fn row(name: &str, confidence: f64, major: bool) -> Suggestion {
    Suggestion {
        profile_name: name.into(),
        field: ProtonField::SteamProton,
        old_name: "GE-Proton9-4".into(),
        new_name: "GE-Proton9-7".into(),
        old_path: "~/stale/GE-Proton9-4/proton".into(),
        new_path: "~/.steam/root/compatibilitytools.d/GE-Proton9-7/proton".into(),
        confidence,
        crosses_major_version: major,
    }
}

fn scan() -> MigrationScan {
    MigrationScan {
        suggestions: vec![
            row("alpha", 0.95, false),
            row("beta", 0.8, true),
            row("gamma", 0.5, false),
        ],
        unmatched: vec![Unmatched {
            profile_name: "delta".into(),
            field: ProtonField::RuntimeProton,
            stale_path: "~/gone/proton".into(),
        }],
    }
}

fn key(name: &str) -> RowKey {
    (name.into(), ProtonField::SteamProton)
}

fn request(name: &str) -> MigrationRequest {
    MigrationRequest {
        profile_name: name.into(),
        field: ProtonField::SteamProton,
        new_path: "~/.steam/root/compatibilitytools.d/GE-Proton9-7/proton".into(),
    }
}

fn scanned(token: u64, scan: MigrationScan) -> ProtonManagerIntent {
    m(MigrationIntent::Scanned {
        token,
        result: Ok(scan),
    })
}

/// Open (scan token 1) and the scan's answer.
fn reviewing() -> Script<ProtonManagerViewModel> {
    Script::new(ProtonManagerViewModel::default())
        .step(
            m(MigrationIntent::Open),
            [fx(MigrationEffect::Scan { token: 1 })],
        )
        .step(m(MigrationIntent::Open), [])
        .step(scanned(1, scan()), [])
}

#[test]
fn only_safe_rows_start_selected_and_badges_match_classic() {
    reviewing()
        .assert_state(|vm| {
            let review = vm.migration();
            assert!(review.is_open());
            assert!(review.is_selected(&key("alpha")));
            assert!(
                !review.is_selected(&key("beta")),
                "major version: manual review"
            );
            assert!(
                !review.is_selected(&key("gamma")),
                "different family: manual review"
            );
            assert!(review.all_safe_selected());
        })
        .into_inner();
    assert_eq!(row("a", 0.95, false).confidence(), Confidence::Upgrade);
    assert_eq!(row("a", 0.8, false).confidence(), Confidence::Older);
    assert_eq!(row("a", 0.8, true).confidence(), Confidence::MajorChange);
    assert_eq!(
        row("a", 0.5, true).confidence(),
        Confidence::DifferentFamily
    );
}

#[test]
fn select_all_toggles_only_the_safe_rows() {
    reviewing()
        .step(m(MigrationIntent::Toggle(key("beta"))), [])
        .step(m(MigrationIntent::ToggleAllSafe), [])
        .assert_state(|vm| {
            let review = vm.migration();
            assert!(!review.is_selected(&key("alpha")));
            assert!(review.is_selected(&key("beta")), "a manual pick stays");
        })
        .step(m(MigrationIntent::ToggleAllSafe), [])
        .assert_state(|vm| assert_eq!(vm.migration().selected_count(), 2))
        .into_inner();
}

#[test]
fn an_explicitly_empty_selection_survives_a_rescan() {
    reviewing()
        .step(m(MigrationIntent::ToggleAllSafe), [])
        .assert_state(|vm| assert_eq!(vm.migration().selected_count(), 0))
        .step(
            m(MigrationIntent::Rescan),
            [fx(MigrationEffect::Scan { token: 2 })],
        )
        .step(scanned(2, scan()), [])
        .assert_state(|vm| assert_eq!(vm.migration().selected_count(), 0, "not re-filled"))
        .into_inner();
}

#[test]
fn apply_selected_sends_one_batch_and_rescans_after() {
    reviewing()
        .step(m(MigrationIntent::Toggle(key("beta"))), [])
        .step(
            m(MigrationIntent::ApplySelected),
            [fx(MigrationEffect::ApplyBatch {
                token: 2,
                requests: vec![request("alpha"), request("beta")],
            })],
        )
        .step(m(MigrationIntent::ApplySelected), [])
        .step(m(MigrationIntent::Toggle(key("gamma"))), [])
        .step(
            m(MigrationIntent::BatchApplied {
                token: 2,
                result: Ok(BatchSummary {
                    applied: 1,
                    skipped: 0,
                    failed: vec![("beta".into(), "Replacement path no longer exists".into())],
                }),
            }),
            [fx(MigrationEffect::Scan { token: 3 })],
        )
        .assert_state(|vm| {
            let review = vm.migration();
            assert!(matches!(review.notice(), Some(ReviewNotice::Batch(s)) if s.applied == 1));
            assert_eq!(review.phase(), &ReviewPhase::Scanning);
            assert!(!review.batch_running());
        })
        // The rescan after a batch does not re-select the safe rows the batch wrote.
        .step(scanned(3, scan()), [])
        .assert_state(|vm| assert_eq!(vm.migration().selected_count(), 0))
        .into_inner();
}

#[test]
fn a_row_applies_on_its_own_and_its_failure_is_shown() {
    reviewing()
        .step(
            m(MigrationIntent::ApplyRow(key("gamma"))),
            [fx(MigrationEffect::ApplyOne {
                token: 2,
                request: request("gamma"),
            })],
        )
        .step(m(MigrationIntent::ApplyRow(key("gamma"))), [])
        // A batch waits for the row.
        .step(m(MigrationIntent::ApplySelected), [])
        .step(
            m(MigrationIntent::RowApplied {
                token: 2,
                key: key("gamma"),
                result: Err(ServiceError::validation(
                    "new_path",
                    "Replacement path no longer exists",
                )),
            }),
            [fx(MigrationEffect::Scan { token: 3 })],
        )
        .assert_state(|vm| {
            assert_eq!(
                vm.migration().notice(),
                Some(&ReviewNotice::Failed(
                    "Replacement path no longer exists".into()
                ))
            );
        })
        .step(scanned(3, scan()), [])
        .assert_state(|vm| assert!(vm.migration().is_selected(&key("alpha")), "kept"))
        .into_inner();
}

#[test]
fn a_failed_scan_is_shown_and_close_resets_everything() {
    Script::new(ProtonManagerViewModel::default())
        .step(
            m(MigrationIntent::Open),
            [fx(MigrationEffect::Scan { token: 1 })],
        )
        .step(
            m(MigrationIntent::Scanned {
                token: 1,
                result: Err(ServiceError::new(ServiceErrorKind::Internal, "scan failed")),
            }),
            [],
        )
        .assert_state(|vm| {
            assert_eq!(
                vm.migration().phase(),
                &ReviewPhase::Failed("scan failed".into())
            );
        })
        .step(
            m(MigrationIntent::Rescan),
            [fx(MigrationEffect::Scan { token: 2 })],
        )
        .step(m(MigrationIntent::Close), [])
        // Late answers after Close change nothing.
        .step(scanned(2, scan()), [])
        .step(
            m(MigrationIntent::BatchApplied {
                token: 2,
                result: Ok(BatchSummary::default()),
            }),
            [],
        )
        .assert_state(|vm| assert!(!vm.migration().is_open()))
        .into_inner();
}

#[test]
fn a_scan_from_a_closed_session_never_fills_the_reopened_review() {
    let stale_rows = MigrationScan {
        suggestions: vec![row("old", 0.95, false)],
        unmatched: Vec::new(),
    };
    Script::new(ProtonManagerViewModel::default())
        .step(
            m(MigrationIntent::Open),
            [fx(MigrationEffect::Scan { token: 1 })],
        )
        .step(m(MigrationIntent::Close), [])
        .step(
            m(MigrationIntent::Open),
            [fx(MigrationEffect::Scan { token: 2 })],
        )
        .step(scanned(1, stale_rows), [])
        .assert_state(|vm| assert_eq!(vm.migration().phase(), &ReviewPhase::Scanning))
        .step(scanned(2, scan()), [])
        .assert_state(|vm| {
            assert!(vm.migration().is_selected(&key("alpha")));
            assert!(!vm.migration().is_selected(&key("old")));
        })
        .into_inner();
}
