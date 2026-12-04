use super::*;
use crate::launch::preview::Severity;
use crate::launch::warnings::LaunchWarning;
use crate::launch::LaunchMethod;
use crate::testing::Script;
use crate::{ServiceError, ServiceErrorKind, ViewModel};

fn report(score: u8, state: &str, blocking: &[&str]) -> OfflineReport {
    OfflineReport {
        profile_name: "Game".into(),
        score,
        readiness_state: state.into(),
        trainer_type: "fling".into(),
        checks: Vec::new(),
        blocking_reasons: blocking.iter().map(|reason| (*reason).into()).collect(),
        checked_at: "2026-12-02T00:00:00Z".into(),
        uncached: false,
    }
}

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
    report(100, "ready", &[])
}

#[test]
fn badge_labels_follow_classic_thresholds() {
    let cases = [
        (
            None,
            None,
            OfflineBadgeKind::Unknown,
            "Unknown",
            "?",
            "Offline readiness: unknown",
        ),
        (
            Some(0),
            Some("unconfigured"),
            OfflineBadgeKind::Unknown,
            "Unknown",
            "?",
            "Offline readiness: unknown, state unconfigured",
        ),
        (
            Some(100),
            Some("unconfigured"),
            OfflineBadgeKind::Unknown,
            "Unknown",
            "?",
            "Offline readiness: unknown, state unconfigured",
        ),
        (
            Some(80),
            None,
            OfflineBadgeKind::Ready,
            "Offline Ready",
            "Ready",
            "Offline readiness: ready, score 80 of 100",
        ),
        (
            Some(79),
            Some("partial"),
            OfflineBadgeKind::Partial,
            "Partial",
            "Partial",
            "Offline readiness: partial, score 79 of 100",
        ),
        (
            Some(50),
            None,
            OfflineBadgeKind::Partial,
            "Partial",
            "Partial",
            "Offline readiness: partial, score 50 of 100",
        ),
        (
            Some(49),
            None,
            OfflineBadgeKind::NotReady,
            "Not Ready",
            "Low",
            "Offline readiness: not ready, score 49 of 100",
        ),
        (
            Some(0),
            Some("blocked_missing_trainer"),
            OfflineBadgeKind::NotReady,
            "Not Ready",
            "Low",
            "Offline readiness: not ready, score 0 of 100",
        ),
        (
            Some(100),
            None,
            OfflineBadgeKind::Computing,
            "Computing…",
            "…",
            "Offline readiness: computing",
        ),
    ];
    for (score, state, kind, label, compact, a11y) in cases {
        let badge = OfflineBadge::derive(score, state, kind == OfflineBadgeKind::Computing);
        assert_eq!(badge.kind(), kind);
        assert_eq!(badge.label(), label);
        assert_eq!(badge.compact_label(), compact);
        assert_eq!(badge.a11y_label(), a11y);
        // A running check hides the score; otherwise it is kept, also for
        // `unconfigured` (Classic shows "Unknown 0").
        assert_eq!(
            badge.score(),
            if kind == OfflineBadgeKind::Computing {
                None
            } else {
                score
            }
        );
    }
    // A blank state reads like no state.
    let blank = OfflineBadge::derive(None, Some(""), false);
    assert_eq!(blank.a11y_label(), "Offline readiness: unknown");
}

#[test]
fn readiness_state_text_replaces_underscores() {
    assert_eq!(
        readiness_state_text("blocked_missing_trainer"),
        "blocked missing trainer"
    );
    assert_eq!(readiness_state_text("ready"), "ready");
    assert_eq!(readiness_state_text(""), "");
}

#[test]
fn a_named_profile_with_a_trainer_path_checks_readiness() {
    Script::new(OfflineTabState::new())
        .step(
            changed("Game", "/t/trainer.exe", LaunchMethod::ProtonRun),
            [check(1, "Game")],
        )
        .assert_state(|s| {
            assert!(s.is_loading());
            assert_eq!(s.profile_name(), "Game");
            assert_eq!(s.generation(), 1);
            assert_eq!(s.badge().kind(), OfflineBadgeKind::Computing);
            assert!(!s.concern());
        })
        .step(
            OfflineIntent::Loaded {
                generation: 1,
                report: ready(),
            },
            [],
        )
        .assert_state(|s| {
            assert!(!s.is_loading());
            assert_eq!(s.report(), Some(&ready()));
            assert_eq!(s.badge().kind(), OfflineBadgeKind::Ready);
            assert!(!s.concern());
        })
        .into_inner();
}

#[test]
fn a_blank_name_or_path_or_a_native_method_clears_without_an_effect() {
    let cleared = |s: &OfflineTabState| {
        assert!(s.report().is_none() && s.error().is_none() && !s.is_loading());
        assert_eq!(s.badge().kind(), OfflineBadgeKind::Unknown);
    };
    Script::new(OfflineTabState::new())
        .step(changed("", "/t/trainer.exe", LaunchMethod::ProtonRun), [])
        .step(changed("Game", "   ", LaunchMethod::SteamApplaunch), [])
        .step(changed("Game", "/t/trainer.exe", LaunchMethod::Native), [])
        .assert_state(cleared)
        .step(
            changed("Game", "/t/trainer.exe", LaunchMethod::SteamApplaunch),
            [check(4, "Game")],
        )
        .step(
            OfflineIntent::Loaded {
                generation: 4,
                report: ready(),
            },
            [],
        )
        // Dropping the trainer path ends the readiness state for the same
        // profile; its launch-path warnings stay.
        .step(
            OfflineIntent::PathWarnings(vec![warning("low_disk_space")]),
            [],
        )
        .step(changed("Game", "", LaunchMethod::SteamApplaunch), [])
        .assert_state(|s| {
            cleared(s);
            assert_eq!(s.warnings(), [warning("low_disk_space")]);
        })
        .step(changed("Game", "/t/trainer.exe", LaunchMethod::Native), [])
        .assert_state(cleared)
        .into_inner();
}

#[test]
fn a_recheck_of_the_same_profile_keeps_its_report_while_loading() {
    Script::new(OfflineTabState::new())
        .step(
            changed("Game", "/a.exe", LaunchMethod::ProtonRun),
            [check(1, "Game")],
        )
        .step(
            OfflineIntent::Loaded {
                generation: 1,
                report: ready(),
            },
            [],
        )
        // A trainer-path edit re-checks; the old report stays on screen.
        .step(
            changed("Game", "/b.exe", LaunchMethod::ProtonRun),
            [check(2, "Game")],
        )
        .assert_state(|s| {
            assert!(s.is_loading());
            assert_eq!(s.report(), Some(&ready()));
            assert_eq!(s.badge().kind(), OfflineBadgeKind::Ready, "not Computing…");
        })
        // The first check's late result is stale.
        .step(
            OfflineIntent::Loaded {
                generation: 1,
                report: report(10, "not_ready", &[]),
            },
            [],
        )
        .assert_state(|s| {
            assert!(s.is_loading());
            assert_eq!(s.report(), Some(&ready()));
        })
        .step(
            OfflineIntent::Loaded {
                generation: 2,
                report: report(70, "partial", &[]),
            },
            [],
        )
        .assert_state(|s| {
            assert!(!s.is_loading());
            assert_eq!(s.report().map(|r| r.score), Some(70));
        })
        .into_inner();
}

#[test]
fn a_failed_check_shows_the_error_and_keeps_the_report() {
    let error = ServiceError::new(ServiceErrorKind::Internal, "boom");
    Script::new(OfflineTabState::new())
        .step(
            changed("Game", "/t.exe", LaunchMethod::ProtonRun),
            [check(1, "Game")],
        )
        .step(
            OfflineIntent::Failed {
                generation: 1,
                error: error.clone(),
            },
            [],
        )
        .assert_state(|s| {
            assert_eq!(s.error(), Some(&error));
            assert!(!s.is_loading());
            assert!(s.report().is_none());
            assert!(s.concern());
        })
        .step(
            changed("Game", "/t.exe", LaunchMethod::ProtonRun),
            [check(2, "Game")],
        )
        .assert_state(|s| assert!(s.error().is_none(), "a new check clears the error"))
        .step(
            OfflineIntent::Loaded {
                generation: 2,
                report: ready(),
            },
            [],
        )
        .step(
            changed("Game", "/u.exe", LaunchMethod::ProtonRun),
            [check(3, "Game")],
        )
        .step(
            OfflineIntent::Failed {
                generation: 3,
                error: error.clone(),
            },
            [],
        )
        .assert_state(|s| {
            assert_eq!(s.report(), Some(&ready()), "the report is kept");
            assert_eq!(s.error(), Some(&error));
            assert!(!s.is_loading());
        })
        // A stale failure changes nothing.
        .step(
            OfflineIntent::Failed {
                generation: 1,
                error: ServiceError::new(ServiceErrorKind::Io, "old"),
            },
            [],
        )
        .assert_state(|s| assert_eq!(s.error(), Some(&error)))
        .into_inner();
}

#[test]
fn a_profile_change_clears_everything_and_drops_stale_results() {
    let hash = VerifiedTrainerHash {
        hash: "abc".into(),
        from_cache: false,
        file_size: 3,
        uncached: false,
    };
    Script::new(OfflineTabState::new())
        .step(
            changed("A", "/t.exe", LaunchMethod::ProtonRun),
            [check(1, "A")],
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
                profile_name: "A".into(),
            }],
        )
        .step(
            changed("B", "/t.exe", LaunchMethod::ProtonRun),
            [check(2, "B")],
        )
        .assert_state(|s| {
            assert_eq!(s.profile_name(), "B");
            assert!(s.report().is_none() && s.error().is_none());
            assert!(s.warnings().is_empty());
            assert!(!s.is_hash_busy());
            assert!(s.is_loading());
        })
        // Everything A started is stale now.
        .step(
            OfflineIntent::Loaded {
                generation: 1,
                report: ready(),
            },
            [],
        )
        .step(
            OfflineIntent::HashVerified {
                generation: 1,
                hash,
            },
            [],
        )
        .step(
            OfflineIntent::Failed {
                generation: 1,
                error: ServiceError::new(ServiceErrorKind::Internal, "late"),
            },
            [],
        )
        .assert_state(|s| {
            assert!(s.report().is_none() && s.error().is_none() && s.is_loading());
        })
        .step(
            OfflineIntent::Loaded {
                generation: 2,
                report: report(55, "partial", &[]),
            },
            [],
        )
        .assert_state(|s| assert_eq!(s.report().map(|r| r.score), Some(55)))
        .into_inner();
}

#[test]
fn concern_follows_the_score_the_blocking_reasons_the_error_and_the_warnings() {
    let mut state = OfflineTabState::new();
    assert!(!state.concern());
    assert_eq!(MIN_OFFLINE_READINESS_SCORE, 60);

    let loaded = |score: u8, state_name: &str, blocking: &[&str]| OfflineIntent::Loaded {
        generation: 1,
        report: report(score, state_name, blocking),
    };
    state.reduce(changed("Game", "/t.exe", LaunchMethod::ProtonRun));
    state.reduce(loaded(60, "ready", &[]));
    assert!(
        !state.offline_warning() && !state.concern(),
        "60 is not under the minimum"
    );

    state.reduce(loaded(59, "ready", &[]));
    assert!(state.offline_warning() && state.concern());

    state.reduce(loaded(
        100,
        "blocked_missing_trainer",
        &["Trainer missing."],
    ));
    assert!(
        state.offline_warning() && state.concern(),
        "blocking reasons count at any score"
    );

    state.reduce(loaded(100, "ready", &[]));
    assert!(!state.concern());
    state.reduce(OfflineIntent::Failed {
        generation: 1,
        error: ServiceError::new(ServiceErrorKind::Io, "x"),
    });
    assert!(state.concern(), "an error is a concern without a low score");

    // A clean report after a failed check clears the error ...
    state.reduce(loaded(100, "ready", &[]));
    assert!(!state.concern());
    // ... and launch-path warnings are a concern of their own.
    state.reduce(OfflineIntent::PathWarnings(vec![warning("low_disk_space")]));
    assert!(state.concern());
}

#[test]
fn new_is_the_default_state() {
    assert_eq!(OfflineTabState::new(), OfflineTabState::default());
    assert_eq!(OfflineTabState::new().generation(), 0);
}
