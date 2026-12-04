//! The Offline tab's launch-path warnings: the stored trainer-hash update,
//! the community warning's Dismiss, a launch's own warnings and the reset.

use super::*;
use crate::launch::preview::Severity;
use crate::launch::warnings::LaunchWarning;
use crate::launch::LaunchMethod;
use crate::testing::Script;

fn warning(code: &str) -> LaunchWarning {
    LaunchWarning {
        message: format!("{code} message"),
        help: "Do something.".into(),
        severity: Severity::Warning,
        code: Some(code.into()),
    }
}

fn changed(name: &str, path: &str, method: LaunchMethod) -> OfflineIntent {
    OfflineIntent::ProfileChanged {
        profile_name: name.into(),
        trainer_host_path: path.into(),
        method,
    }
}

fn check(generation: u64, name: &str) -> OfflineEffect {
    OfflineEffect::CheckReadiness {
        generation,
        profile_name: name.into(),
    }
}

fn ready() -> OfflineReport {
    OfflineReport {
        profile_name: "Game".into(),
        score: 100,
        readiness_state: "ready".into(),
        trainer_type: "fling".into(),
        checks: Vec::new(),
        blocking_reasons: Vec::new(),
        checked_at: "2026-12-02T00:00:00Z".into(),
        uncached: false,
    }
}

#[test]
fn the_hash_update_resolves_the_trainer_hash_warnings() {
    let hash = VerifiedTrainerHash {
        hash: "abc".into(),
        from_cache: false,
        file_size: 3,
        uncached: false,
    };
    Script::new(OfflineTabState::new())
        // Without a profile there is nothing to hash.
        .step(OfflineIntent::UpdateStoredHash, [])
        .assert_state(|s| assert!(!s.is_hash_busy()))
        .step(
            changed("Game", "/t.exe", LaunchMethod::ProtonRun),
            [check(1, "Game")],
        )
        .step(
            OfflineIntent::Loaded {
                generation: 1,
                report: ready(),
            },
            [],
        )
        .step(
            OfflineIntent::PathWarnings(vec![
                warning("low_disk_space"),
                warning(TRAINER_HASH_MISMATCH),
                warning(TRAINER_HASH_COMMUNITY_MISMATCH),
                warning(TRAINER_HASH_VERIFY_FAILED),
            ]),
            [],
        )
        .step(
            OfflineIntent::UpdateStoredHash,
            [OfflineEffect::VerifyTrainerHash {
                generation: 1,
                profile_name: "Game".into(),
            }],
        )
        .assert_state(|s| assert!(s.is_hash_busy()))
        // Refused while one runs (Classic disabled the button).
        .step(OfflineIntent::UpdateStoredHash, [])
        .assert_state(|s| assert!(s.is_hash_busy()))
        .step(
            OfflineIntent::HashVerified {
                generation: 1,
                hash,
            },
            [],
        )
        .assert_state(|s| {
            assert!(!s.is_hash_busy());
            assert_eq!(
                s.warnings(),
                [
                    warning("low_disk_space"),
                    warning(TRAINER_HASH_COMMUNITY_MISMATCH)
                ]
            );
        })
        .into_inner();
}

#[test]
fn a_failed_hash_update_appends_exactly_one_warning() {
    let failure = |message: &str| LaunchWarning {
        message: format!("Could not update stored trainer hash: {message}"),
        help: HASH_UPDATE_FAILED_HELP.into(),
        severity: Severity::Warning,
        code: Some(TRAINER_HASH_VERIFY_FAILED.into()),
    };
    Script::new(OfflineTabState::new())
        .step(
            changed("Game", "/t.exe", LaunchMethod::ProtonRun),
            [check(1, "Game")],
        )
        .step(
            OfflineIntent::PathWarnings(vec![warning(TRAINER_HASH_MISMATCH)]),
            [],
        )
        .step(
            OfflineIntent::UpdateStoredHash,
            [OfflineEffect::VerifyTrainerHash {
                generation: 1,
                profile_name: "Game".into(),
            }],
        )
        .step(
            OfflineIntent::HashUpdateFailed {
                generation: 1,
                message: "Trainer file not found".into(),
            },
            [],
        )
        .assert_state(|s| {
            assert!(!s.is_hash_busy());
            assert_eq!(
                s.warnings(),
                [
                    warning(TRAINER_HASH_MISMATCH),
                    failure("Trainer file not found")
                ]
            );
            assert!(s.concern());
        })
        // A second failure replaces the first instead of stacking.
        .step(
            OfflineIntent::UpdateStoredHash,
            [OfflineEffect::VerifyTrainerHash {
                generation: 1,
                profile_name: "Game".into(),
            }],
        )
        .step(
            OfflineIntent::HashUpdateFailed {
                generation: 1,
                message: "Still missing".into(),
            },
            [],
        )
        .assert_state(|s| {
            assert_eq!(
                s.warnings(),
                [warning(TRAINER_HASH_MISMATCH), failure("Still missing")]
            );
        })
        // A stale failure is ignored.
        .step(
            OfflineIntent::HashUpdateFailed {
                generation: 0,
                message: "old".into(),
            },
            [],
        )
        .assert_state(|s| assert_eq!(s.warnings().len(), 2))
        .into_inner();
}

#[test]
fn dismiss_removes_only_the_community_warning() {
    Script::new(OfflineTabState::new())
        .step(
            OfflineIntent::PathWarnings(vec![
                warning(TRAINER_HASH_COMMUNITY_MISMATCH),
                warning(TRAINER_HASH_MISMATCH),
                warning("low_disk_space"),
            ]),
            [],
        )
        .step(OfflineIntent::DismissCommunityWarning, [])
        .assert_state(|s| {
            assert_eq!(
                s.warnings(),
                [warning(TRAINER_HASH_MISMATCH), warning("low_disk_space")]
            );
        })
        .step(OfflineIntent::DismissCommunityWarning, [])
        .assert_state(|s| assert_eq!(s.warnings().len(), 2))
        .into_inner();
}

#[test]
fn path_warnings_replace_the_list() {
    Script::new(OfflineTabState::new())
        .step(
            OfflineIntent::PathWarnings(vec![warning("a"), warning("b")]),
            [],
        )
        .assert_state(|s| assert!(s.concern()))
        .step(OfflineIntent::PathWarnings(vec![warning("c")]), [])
        .assert_state(|s| {
            assert_eq!(s.warnings(), [warning("c")]);
            assert!(s.concern());
        })
        .step(OfflineIntent::PathWarnings(Vec::new()), [])
        .assert_state(|s| assert!(!s.concern()))
        .into_inner();
}

#[test]
fn clear_empties_everything_but_the_profile() {
    Script::new(OfflineTabState::new())
        .step(
            changed("Game", "/t.exe", LaunchMethod::ProtonRun),
            [check(1, "Game")],
        )
        .step(
            OfflineIntent::Loaded {
                generation: 1,
                report: ready(),
            },
            [],
        )
        .step(
            OfflineIntent::PathWarnings(vec![warning(TRAINER_HASH_MISMATCH)]),
            [],
        )
        .step(
            OfflineIntent::UpdateStoredHash,
            [OfflineEffect::VerifyTrainerHash {
                generation: 1,
                profile_name: "Game".into(),
            }],
        )
        .step(OfflineIntent::Clear, [])
        .assert_state(|s| {
            assert_eq!(s.profile_name(), "Game");
            assert!(
                s.report().is_none()
                    && s.error().is_none()
                    && !s.is_loading()
                    && s.warnings().is_empty()
                    && !s.is_hash_busy(),
                "everything else is empty"
            );
            assert!(!s.concern());
        })
        // Classic does not cancel a check in flight on reset: its result
        // still lands.
        .step(
            changed("Game", "/t.exe", LaunchMethod::ProtonRun),
            [check(2, "Game")],
        )
        .step(OfflineIntent::Clear, [])
        .step(
            OfflineIntent::Loaded {
                generation: 2,
                report: ready(),
            },
            [],
        )
        .assert_state(|s| assert_eq!(s.report(), Some(&ready())))
        .into_inner();
}

#[test]
fn a_hash_update_started_before_clear_changes_nothing_after_it() {
    let hash = VerifiedTrainerHash {
        hash: "abc".into(),
        from_cache: false,
        file_size: 3,
        uncached: false,
    };
    Script::new(OfflineTabState::new())
        .step(
            changed("Game", "/t.exe", LaunchMethod::ProtonRun),
            [check(1, "Game")],
        )
        .step(
            OfflineIntent::UpdateStoredHash,
            [OfflineEffect::VerifyTrainerHash {
                generation: 1,
                profile_name: "Game".into(),
            }],
        )
        .step(OfflineIntent::Clear, [])
        .step(
            OfflineIntent::PathWarnings(vec![warning(TRAINER_HASH_MISMATCH)]),
            [],
        )
        .step(
            OfflineIntent::UpdateStoredHash,
            [OfflineEffect::VerifyTrainerHash {
                generation: 2,
                profile_name: "Game".into(),
            }],
        )
        // The update from before the clear lands late: the new one keeps
        // running and no failure warning is added.
        .step(
            OfflineIntent::HashUpdateFailed {
                generation: 1,
                message: "late".into(),
            },
            [],
        )
        .step(
            OfflineIntent::HashVerified {
                generation: 1,
                hash: hash.clone(),
            },
            [],
        )
        .assert_state(|s| {
            assert!(s.is_hash_busy());
            assert_eq!(s.warnings(), [warning(TRAINER_HASH_MISMATCH)]);
        })
        .step(OfflineIntent::UpdateStoredHash, [])
        .step(
            OfflineIntent::HashVerified {
                generation: 2,
                hash,
            },
            [],
        )
        .assert_state(|s| {
            assert!(!s.is_hash_busy());
            assert!(s.warnings().is_empty());
        })
        .into_inner();
}

#[test]
fn a_recheck_of_the_same_profile_keeps_a_running_hash_update() {
    let hash = VerifiedTrainerHash {
        hash: "abc".into(),
        from_cache: false,
        file_size: 3,
        uncached: false,
    };
    Script::new(OfflineTabState::new())
        .step(
            changed("Game", "/t.exe", LaunchMethod::ProtonRun),
            [check(1, "Game")],
        )
        .step(
            OfflineIntent::PathWarnings(vec![warning(TRAINER_HASH_MISMATCH)]),
            [],
        )
        .step(
            OfflineIntent::UpdateStoredHash,
            [OfflineEffect::VerifyTrainerHash {
                generation: 1,
                profile_name: "Game".into(),
            }],
        )
        .step(
            changed("Game", "/t.exe", LaunchMethod::ProtonRun),
            [check(2, "Game")],
        )
        .assert_state(|s| assert!(s.is_hash_busy()))
        .step(
            OfflineIntent::HashVerified {
                generation: 1,
                hash,
            },
            [],
        )
        .assert_state(|s| {
            assert!(!s.is_hash_busy());
            assert!(s.warnings().is_empty());
        })
        .into_inner();
}

#[test]
fn an_uncached_hash_update_reports_the_baseline_was_not_saved() {
    let hash = VerifiedTrainerHash {
        hash: "abc".into(),
        from_cache: false,
        file_size: 3,
        uncached: true,
    };
    Script::new(OfflineTabState::new())
        .step(
            changed("Game", "/t.exe", LaunchMethod::ProtonRun),
            [check(1, "Game")],
        )
        .step(
            OfflineIntent::PathWarnings(vec![warning(TRAINER_HASH_MISMATCH)]),
            [],
        )
        .step(
            OfflineIntent::UpdateStoredHash,
            [OfflineEffect::VerifyTrainerHash {
                generation: 1,
                profile_name: "Game".into(),
            }],
        )
        .step(
            OfflineIntent::HashVerified {
                generation: 1,
                hash,
            },
            [],
        )
        .assert_state(|s| {
            assert!(!s.is_hash_busy());
            // Nothing was stored, so the mismatch stays and the update says why.
            assert_eq!(
                s.warnings(),
                [
                    warning(TRAINER_HASH_MISMATCH),
                    LaunchWarning {
                        message: format!(
                            "Could not update stored trainer hash: {HASH_BASELINE_NOT_SAVED}"
                        ),
                        help: HASH_UPDATE_FAILED_HELP.into(),
                        severity: Severity::Warning,
                        code: Some(TRAINER_HASH_VERIFY_FAILED.into()),
                    }
                ]
            );
        })
        .into_inner();
}
