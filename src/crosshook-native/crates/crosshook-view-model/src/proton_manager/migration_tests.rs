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

fn reviewing() -> Script<ProtonManagerViewModel> {
    Script::new(ProtonManagerViewModel::default())
        .step(m(MigrationIntent::Open), [fx(MigrationEffect::Scan)])
        .step(m(MigrationIntent::Open), [])
        .step(m(MigrationIntent::Scanned(Ok(scan()))), [])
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
fn apply_selected_sends_one_batch_and_rescans_after() {
    reviewing()
        .step(m(MigrationIntent::Toggle(key("beta"))), [])
        .step(
            m(MigrationIntent::ApplySelected),
            [fx(MigrationEffect::ApplyBatch(vec![
                request("alpha"),
                request("beta"),
            ]))],
        )
        .step(m(MigrationIntent::ApplySelected), [])
        .step(m(MigrationIntent::Toggle(key("gamma"))), [])
        .step(
            m(MigrationIntent::BatchApplied(Ok(BatchSummary {
                applied: 1,
                skipped: 0,
                failed: vec![("beta".into(), "Replacement path no longer exists".into())],
            }))),
            [fx(MigrationEffect::Scan)],
        )
        .assert_state(|vm| {
            let review = vm.migration();
            assert!(matches!(review.notice(), Some(ReviewNotice::Batch(s)) if s.applied == 1));
            assert_eq!(review.phase(), &ReviewPhase::Scanning);
            assert!(!review.batch_running());
        })
        .into_inner();
}

#[test]
fn a_row_applies_on_its_own_and_its_failure_is_shown() {
    reviewing()
        .step(
            m(MigrationIntent::ApplyRow(key("gamma"))),
            [fx(MigrationEffect::ApplyOne(request("gamma")))],
        )
        .step(m(MigrationIntent::ApplyRow(key("gamma"))), [])
        // A batch waits for the row.
        .step(m(MigrationIntent::ApplySelected), [])
        .step(
            m(MigrationIntent::RowApplied {
                key: key("gamma"),
                result: Err(ServiceError::validation(
                    "new_path",
                    "Replacement path no longer exists",
                )),
            }),
            [fx(MigrationEffect::Scan)],
        )
        .assert_state(|vm| {
            assert_eq!(
                vm.migration().notice(),
                Some(&ReviewNotice::Failed(
                    "Replacement path no longer exists".into()
                ))
            );
        })
        .step(m(MigrationIntent::Scanned(Ok(scan()))), [])
        .assert_state(|vm| assert!(vm.migration().is_selected(&key("alpha")), "kept"))
        .into_inner();
}

#[test]
fn a_failed_scan_is_shown_and_close_resets_everything() {
    Script::new(ProtonManagerViewModel::default())
        .step(m(MigrationIntent::Open), [fx(MigrationEffect::Scan)])
        .step(
            m(MigrationIntent::Scanned(Err(ServiceError::new(
                ServiceErrorKind::Internal,
                "scan failed",
            )))),
            [],
        )
        .assert_state(|vm| {
            assert_eq!(
                vm.migration().phase(),
                &ReviewPhase::Failed("scan failed".into())
            );
        })
        .step(m(MigrationIntent::Rescan), [fx(MigrationEffect::Scan)])
        .step(m(MigrationIntent::Close), [])
        // Late answers after Close change nothing.
        .step(m(MigrationIntent::Scanned(Ok(scan()))), [])
        .step(
            m(MigrationIntent::BatchApplied(Ok(BatchSummary::default()))),
            [],
        )
        .assert_state(|vm| assert!(!vm.migration().is_open()))
        .into_inner();
}
