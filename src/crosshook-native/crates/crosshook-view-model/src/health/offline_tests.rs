//! Offline readiness and the offline trainer info dialog's data.

use std::sync::Arc;

use super::offline::OfflineReport;
use super::*;
use crate::testing::Script;
use crate::{ServiceError, ServiceErrorKind, ViewModel};

fn failed() -> ServiceError {
    ServiceError::new(ServiceErrorKind::Internal, "boom")
}

fn report(name: &str) -> Report {
    Report {
        name: name.to_owned(),
        metadata: Some(Metadata::default()),
        ..Report::default()
    }
}

fn summary(reports: Vec<Report>) -> Summary {
    let mut summary = Summary {
        profiles: Arc::new(reports.into_iter().map(Arc::new).collect()),
        ..Summary::default()
    };
    summary.recount();
    summary
}

const MOUNT: [HealthEffect; 5] = [
    HealthEffect::LoadCached,
    HealthEffect::LoadStartup,
    HealthEffect::LoadOfflineCached,
    HealthEffect::LoadStartupOffline,
    HealthEffect::LoadStartupVersionScan,
];

#[test]
fn offline_readiness_paints_cached_then_scans_once_after_startup() {
    let cached = OfflineReport {
        profile_name: "a".into(),
        score: 40,
        ..OfflineReport::default()
    };
    let live = OfflineReport {
        score: 85,
        ..cached.clone()
    };
    let _ = Script::new(HealthDashboard::default())
        .step(HealthIntent::Mount, MOUNT)
        .step(HealthIntent::OfflineCachedLoaded(Ok(vec![cached])), [])
        .assert_state(|vm| assert_eq!(vm.offline_for("a").map(|r| r.score), Some(40)))
        // The startup job is still running: wait for its event.
        .step(HealthIntent::StartupOfflineLoaded(Ok(false)), [])
        .step(
            HealthIntent::StartupOfflineFinished,
            [HealthEffect::ScanOffline],
        )
        .step(HealthIntent::StartupOfflineLoaded(Ok(true)), [])
        .step(HealthIntent::StartupOfflineFinished, [])
        .step(HealthIntent::OfflineScanned(Ok(vec![live])), [])
        .assert_state(|vm| assert_eq!(vm.offline_for("a").map(|r| r.score), Some(85)))
        .step(HealthIntent::OfflineScanned(Err(failed())), [])
        .assert_state(|vm| assert_eq!(vm.offline_for("a").map(|r| r.score), Some(85)));
}

#[test]
fn the_offline_score_sorts_with_unscored_rows_last_ascending_first() {
    let mut vm = HealthDashboard::default();
    vm.reduce(HealthIntent::StartupLoaded(Ok(StartupHealth::Complete(
        summary(vec![report("none"), report("high"), report("low")]),
    ))));
    let at = |name: &str, score| OfflineReport {
        profile_name: name.into(),
        score,
        ..OfflineReport::default()
    };
    vm.reduce(HealthIntent::OfflineScanned(Ok(vec![
        at("high", 90),
        at("low", 10),
    ])));
    vm.reduce(HealthIntent::SortBy(SortField::OfflineScore));
    let shown: Vec<_> = vm
        .visible()
        .iter()
        .map(|&i| vm.rows()[i].name.clone())
        .collect();
    assert_eq!(shown, ["none", "low", "high"]);
}

#[test]
fn the_trainer_info_dialog_reads_the_catalog_once_and_verifies_hashes() {
    use super::offline::{HashCheck, TrainerCatalog, TrainerType};
    let aurora = TrainerType {
        id: "aurora".into(),
        offline_capability: "conditional_key".into(),
        ..TrainerType::default()
    };
    let _ = Script::new(HealthDashboard::default())
        .step(
            HealthIntent::TrainerInfoOpened,
            [HealthEffect::LoadTrainerTypes],
        )
        .step(HealthIntent::TrainerTypesLoaded(Err(failed())), [])
        .assert_state(|vm| assert!(vm.trainer_catalog_failed()))
        .step(
            HealthIntent::TrainerInfoOpened,
            [HealthEffect::LoadTrainerTypes],
        )
        .step(
            HealthIntent::TrainerTypesLoaded(Ok(TrainerCatalog {
                types: vec![aurora],
                steam_deck: true,
            })),
            [],
        )
        .step(HealthIntent::TrainerInfoOpened, [])
        .assert_state(|vm| {
            assert!(vm.steam_deck());
            assert!(!vm.trainer_catalog_failed());
            let entry = vm.trainer_type("aurora").expect("catalog");
            assert_eq!(
                entry.capability_text(),
                "Works offline after offline keys are activated."
            );
        })
        .step(
            HealthIntent::VerifyHash("p".into()),
            [HealthEffect::VerifyHash { name: "p".into() }],
        )
        .assert_state(|vm| assert_eq!(vm.hash_check("p"), Some(None)))
        .step(HealthIntent::VerifyHash("p".into()), [])
        .step(
            HealthIntent::HashVerified {
                name: "p".into(),
                result: Ok(HashCheck {
                    hash: "abc".into(),
                    from_cache: true,
                    file_size: 3,
                    uncached: false,
                }),
            },
            // A verified hash re-checks the profile, so its readiness follows.
            [HealthEffect::Single {
                name: "p".into(),
                epoch: 0,
            }],
        )
        .assert_state(|vm| {
            assert!(matches!(vm.hash_check("p"), Some(Some(Ok(h))) if h.hash == "abc"));
            assert!(vm.is_rechecking("p"));
        });
}

#[test]
fn an_uncached_hash_verify_rescans_offline_readiness() {
    use super::offline::HashCheck;
    let uncached = OfflineReport {
        profile_name: "p".into(),
        score: 55,
        uncached: true,
        ..OfflineReport::default()
    };
    let verified = |name: &str, uncached| HealthIntent::HashVerified {
        name: name.into(),
        result: Ok(HashCheck {
            hash: "abc".into(),
            from_cache: false,
            file_size: 3,
            uncached,
        }),
    };
    let single = |name: &str| HealthEffect::Single {
        name: name.into(),
        epoch: 0,
    };
    let _ = Script::new(HealthDashboard::default())
        .step(
            HealthIntent::StartupOfflineFinished,
            [HealthEffect::ScanOffline],
        )
        .step(HealthIntent::OfflineScanned(Ok(vec![uncached])), [])
        // Without the metadata store the health re-check carries no offline
        // readiness, so the score only follows through a fresh scan.
        .step(
            verified("p", true),
            [single("p"), HealthEffect::ScanOffline],
        )
        // Verifies while that scan runs collapse into one trailing scan.
        .step(verified("q", true), [single("q")])
        .step(verified("r", true), [single("r")])
        .step(
            HealthIntent::OfflineScanned(Ok(Vec::new())),
            [HealthEffect::ScanOffline],
        )
        .step(HealthIntent::OfflineScanned(Ok(Vec::new())), [])
        // A cached verify relies on the health re-check alone.
        .step(verified("s", false), [single("s")]);
}
