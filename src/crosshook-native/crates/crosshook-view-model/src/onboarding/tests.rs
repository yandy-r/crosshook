use super::*;
use crate::launch::LaunchMethod::{Native, ProtonRun};
use crate::testing::Script;
use crate::{ServiceError, ServiceErrorKind};
use OnboardingEffect as E;
use OnboardingIntent as I;
use OnboardingStage as S;

fn request(id: u64) -> RequestId {
    RequestId(id)
}

fn check(id: u64) -> E {
    E::CheckReadiness {
        request: request(id),
    }
}

fn cache(id: u64) -> E {
    E::LoadCachedSnapshot {
        request: request(id),
    }
}

/// The cache read of the first opening answers.
fn cached_answer(result: Result<Option<ReadinessSnapshot>, ServiceError>) -> I {
    I::CachedLoaded {
        request: request(1),
        result,
    }
}

fn snapshot(failures: usize) -> ReadinessSnapshot {
    ReadinessSnapshot {
        critical_failures: failures,
        all_passed: failures == 0,
        checked_at: Some("saved at 09:00".into()),
        ..ReadinessSnapshot::default()
    }
}

/// A probe answer: the bridge already stamped its label.
fn live(failures: usize) -> ReadinessSnapshot {
    ReadinessSnapshot {
        checked_at: Some("10:00:00".into()),
        ..snapshot(failures)
    }
}

fn error(message: &str) -> ServiceError {
    ServiceError::new(ServiceErrorKind::Internal, message)
}

fn open() -> Script<OnboardingWizard> {
    Script::new(OnboardingWizard::default()).step(I::Open { seed: None }, [cache(1), check(1)])
}

fn finished(id: u64, result: Result<ReadinessSnapshot, ServiceError>) -> I {
    I::ChecksFinished {
        request: request(id),
        result,
    }
}

fn at_review() -> Script<OnboardingWizard> {
    let mut script = open();
    for _ in 0..3 {
        script = script.step(I::Next { method: ProtonRun }, []);
    }
    script
        .step(I::Next { method: ProtonRun }, [])
        .assert_state(|w| {
            assert_eq!(w.stage(), S::Review);
        })
}

fn save_when(name: &str, existing: &[&str], ready: bool) -> I {
    I::Save {
        name: name.into(),
        existing_names: existing.iter().map(|n| (*n).to_owned()).collect(),
        ready,
    }
}

fn save(name: &str, existing: &[&str]) -> I {
    save_when(name, existing, true)
}

#[test]
fn open_loads_the_cache_and_starts_a_probe() {
    let _ = open().assert_state(|w| {
        assert!(w.is_open());
        assert_eq!(w.stage(), S::IdentityGame);
        let view = w.readiness();
        assert!(view.is_running && view.snapshot.is_none() && !view.is_stale);
        assert_eq!(w.title(), "Identity & Game");
        assert_eq!(w.eyebrow(ProtonRun), "Step 1 of 5");
        assert!(!w.can_go_back());
    });
}

#[test]
fn open_keeps_the_seed_for_the_host() {
    let seed = ProfileCreateSeed {
        game_name: "Quest".into(),
        ..ProfileCreateSeed::default()
    };
    let _ = Script::new(OnboardingWizard::default())
        .step(
            I::Open {
                seed: Some(seed.clone()),
            },
            [cache(1), check(1)],
        )
        .assert_state(|w| assert_eq!(w.seed(), Some(&seed)));
}

#[test]
fn closed_wizard_ignores_everything_but_open() {
    let _ = Script::new(OnboardingWizard::default())
        .step(I::RunChecks, [])
        .step(I::Next { method: ProtonRun }, [])
        .step(I::Skip, [])
        .step(save("A", &[]), [])
        .step(cached_answer(Ok(Some(snapshot(0)))), [])
        .assert_state(|w| assert!(!w.is_open() && w.readiness().snapshot.is_none()));
}

#[test]
fn the_cached_snapshot_shows_first_then_the_live_one_replaces_it() {
    let _ = open()
        .step(cached_answer(Ok(Some(snapshot(2)))), [])
        .assert_state(|w| {
            let view = w.readiness();
            assert_eq!(view.source, Some(SnapshotSource::Cached));
            assert!(view.is_running);
            assert_eq!(view.last_checked, Some("saved at 09:00"));
            assert_eq!(
                view.snapshot.map(summary_line),
                Some("2 issue(s) found.".into())
            );
        })
        .step(finished(1, Ok(live(0))), [])
        .assert_state(|w| {
            let view = w.readiness();
            assert_eq!(view.source, Some(SnapshotSource::Live));
            assert!(!view.is_running && !view.is_stale && view.error.is_none());
            assert_eq!(view.last_checked, Some("10:00:00"));
            assert_eq!(
                view.snapshot.map(summary_line),
                Some("All checks passed.".into())
            );
        });
}

#[test]
fn a_cache_answer_after_the_live_result_does_not_replace_it() {
    let _ = open()
        .step(finished(1, Ok(live(0))), [])
        .step(cached_answer(Ok(Some(snapshot(5)))), [])
        .assert_state(|w| {
            let view = w.readiness();
            assert_eq!(view.source, Some(SnapshotSource::Live));
            assert_eq!(view.snapshot.map(|s| s.critical_failures), Some(0));
        });
}

#[test]
fn a_cache_failure_is_ignored() {
    let _ = open()
        .step(cached_answer(Err(error("no store"))), [])
        .assert_state(|w| {
            let view = w.readiness();
            assert!(view.snapshot.is_none() && view.error.is_none() && view.is_running);
        });
}

#[test]
fn a_stale_check_answer_is_dropped() {
    let _ = open()
        .step(finished(7, Ok(live(0))), [])
        .assert_state(|w| {
            assert!(w.readiness().snapshot.is_none() && w.readiness().is_running);
        })
        .step(finished(1, Ok(live(0))), [])
        .step(finished(1, Err(error("late"))), [])
        .assert_state(|w| assert!(w.readiness().error.is_none()));
}

#[test]
fn an_answer_from_a_previous_opening_is_dropped() {
    let _ = open()
        .step(I::Open { seed: None }, [cache(2), check(2)])
        .step(finished(1, Ok(live(0))), [])
        .assert_state(|w| assert!(w.readiness().snapshot.is_none()))
        .step(finished(2, Ok(live(1))), [])
        .assert_state(|w| assert!(w.readiness().snapshot.is_some()));
}

#[test]
fn a_failed_check_keeps_the_cached_snapshot_and_marks_it_stale() {
    let _ = open()
        .step(cached_answer(Ok(Some(snapshot(1)))), [])
        .step(finished(1, Err(error("probe broke"))), [])
        .assert_state(|w| {
            let view = w.readiness();
            assert_eq!(view.source, Some(SnapshotSource::Cached));
            assert!(view.is_stale && !view.is_running);
            assert_eq!(view.stale_note, Some(STALE_NOTE));
            assert_eq!(view.error, Some("probe broke"));
        });
}

#[test]
fn a_cache_answer_after_a_failed_probe_shows_it_as_stale() {
    let _ = open()
        .step(finished(1, Err(error("probe broke"))), [])
        .assert_state(|w| {
            let view = w.readiness();
            assert!(view.snapshot.is_none() && !view.is_stale && view.stale_note.is_none());
            assert_eq!(view.error, Some("probe broke"));
        })
        .step(cached_answer(Ok(Some(snapshot(1)))), [])
        .assert_state(|w| {
            let view = w.readiness();
            assert_eq!(view.source, Some(SnapshotSource::Cached));
            assert!(view.is_stale);
            assert_eq!(view.stale_note, Some(STALE_NOTE));
            assert_eq!(view.error, Some("probe broke"));
        });
}

#[test]
fn running_checks_again_after_a_failure_clears_the_stale_note_and_error() {
    let _ = open()
        .step(cached_answer(Ok(Some(snapshot(1)))), [])
        .step(finished(1, Err(error("probe broke"))), [])
        .assert_state(|w| assert!(w.readiness().is_stale))
        .step(I::RunChecks, [check(2)])
        .assert_state(|w| {
            let view = w.readiness();
            assert!(view.is_running && !view.is_stale);
            assert_eq!(view.stale_note, None);
            assert_eq!(view.error, None);
            assert_eq!(
                view.source,
                Some(SnapshotSource::Cached),
                "the snapshot stays while rerunning"
            );
        })
        .step(finished(2, Ok(live(0))), [])
        .assert_state(|w| assert!(!w.readiness().is_stale));
}

#[test]
fn a_failed_check_without_a_snapshot_shows_only_the_error() {
    let _ = open()
        .step(finished(1, Err(error("  "))), [])
        .assert_state(|w| {
            let view = w.readiness();
            assert!(view.snapshot.is_none() && !view.is_stale);
            assert_eq!(view.error, Some(CHECK_FAILED));
        });
}

#[test]
fn run_checks_is_a_no_op_while_running_and_clears_the_error_when_it_starts() {
    let _ = open()
        .step(I::RunChecks, [])
        .step(finished(1, Err(error("down"))), [])
        .step(I::RunChecks, [check(2)])
        .assert_state(|w| {
            assert!(w.readiness().is_running && w.readiness().error.is_none());
        })
        .step(I::RunChecks, [])
        .step(finished(2, Ok(live(0))), [])
        .step(I::RunChecks, [check(3)])
        .assert_state(|w| {
            let view = w.readiness();
            assert!(view.is_running);
            assert_eq!(
                view.source,
                Some(SnapshotSource::Live),
                "the old result stays while rerunning"
            );
        });
}

#[test]
fn a_failed_rerun_marks_the_live_result_stale() {
    let _ = open()
        .step(finished(1, Ok(live(0))), [])
        .step(I::RunChecks, [check(2)])
        .step(finished(2, Err(error("down"))), [])
        .assert_state(|w| {
            let view = w.readiness();
            assert_eq!(view.source, Some(SnapshotSource::Live));
            assert!(view.is_stale);
        });
}

#[test]
fn native_skips_the_trainer_forward_and_back() {
    let _ = open()
        .step(I::Next { method: Native }, [])
        .assert_state(|w| assert_eq!(w.stage(), S::Runtime))
        .step(I::Next { method: Native }, [])
        .assert_state(|w| {
            assert_eq!(w.stage(), S::Media);
            assert_eq!(w.eyebrow(Native), "Step 3 of 4");
        })
        .step(I::Back { method: Native }, [])
        .assert_state(|w| assert_eq!(w.stage(), S::Runtime));
}

#[test]
fn other_methods_pass_through_the_trainer() {
    let _ = open()
        .step(I::Next { method: ProtonRun }, [])
        .step(I::Next { method: ProtonRun }, [])
        .assert_state(|w| assert_eq!(w.stage(), S::Trainer))
        .step(I::Back { method: ProtonRun }, [])
        .assert_state(|w| assert_eq!(w.stage(), S::Runtime));
}

#[test]
fn navigation_clamps_and_review_only_saves() {
    let _ = open()
        .step(I::Back { method: ProtonRun }, [])
        .assert_state(|w| {
            assert_eq!(w.stage(), S::IdentityGame);
            assert!(!w.can_go_back());
        });
    let _ = at_review()
        .step(I::Next { method: ProtonRun }, [])
        .assert_state(|w| {
            assert_eq!(w.stage(), S::Review, "Next is not offered on review");
            assert!(w.can_go_back());
        })
        .step(I::Back { method: ProtonRun }, [])
        .assert_state(|w| assert_eq!(w.stage(), S::Media));
}

#[test]
fn duplicate_names_show_a_banner_until_the_name_is_edited() {
    let _ = at_review()
        .step(save("  Existing Game ", &["Existing Game"]), [])
        .assert_state(|w| {
            assert_eq!(
                w.banner(),
                Some("A profile named \"Existing Game\" already exists. Choose a different name.")
            );
            assert!(!w.is_saving());
        })
        .step(I::NameEdited, [])
        .assert_state(|w| assert_eq!(w.banner(), None))
        .step(
            save("Existing Game 2", &["Existing Game"]),
            [E::SaveDraft {
                name: "Existing Game 2".into(),
            }],
        );
}

#[test]
fn the_duplicate_check_is_exact_and_case_sensitive() {
    let _ = at_review().step(
        save("existing game", &["Existing Game"]),
        [E::SaveDraft {
            name: "existing game".into(),
        }],
    );
}

#[test]
fn save_does_nothing_until_every_required_field_is_satisfied() {
    let _ = at_review()
        .step(save_when("Game", &[], false), [])
        .assert_state(|w| assert!(!w.is_saving() && w.banner().is_none()))
        .step(save_when("Taken", &["Taken"], false), [])
        .assert_state(|w| assert!(w.banner().is_none(), "no banner while not ready"))
        .step(
            save_when("Game", &[], true),
            [E::SaveDraft {
                name: "Game".into(),
            }],
        );
}

#[test]
fn a_blank_name_does_nothing() {
    let _ = at_review()
        .step(save("   ", &[]), [])
        .assert_state(|w| assert!(!w.is_saving() && w.banner().is_none()));
}

#[test]
fn save_only_works_on_the_review_stage() {
    let _ = open().step(save("Game", &[]), []);
}

#[test]
fn save_then_dismiss_then_close_with_the_name() {
    let _ = at_review()
        .step(
            save(" Game ", &[]),
            [E::SaveDraft {
                name: "Game".into(),
            }],
        )
        .assert_state(|w| {
            assert!(w.is_saving());
            assert_eq!(w.save_label(), "Saving...");
            assert!(!w.save_enabled(true));
        })
        .step(save("Game", &[]), [])
        .step(I::SaveFinished(Ok("Game".into())), [E::DismissOnboarding])
        .assert_state(|w| assert!(w.is_open()))
        .step(
            I::Dismissed(Ok(())),
            [E::Close {
                created: Some("Game".into()),
            }],
        )
        .assert_state(|w| assert!(!w.is_open() && !w.is_saving()));
}

#[test]
fn a_dismiss_failure_still_closes_with_the_saved_name() {
    let _ = at_review()
        .step(
            save("Game", &[]),
            [E::SaveDraft {
                name: "Game".into(),
            }],
        )
        .step(I::SaveFinished(Ok("Game".into())), [E::DismissOnboarding])
        .step(
            I::Dismissed(Err(error("settings are read-only"))),
            [E::Close {
                created: Some("Game".into()),
            }],
        );
}

#[test]
fn a_failed_save_keeps_the_wizard_open_and_shows_the_error() {
    let _ = at_review()
        .step(
            save("Game", &[]),
            [E::SaveDraft {
                name: "Game".into(),
            }],
        )
        .step(I::SaveFinished(Err(error("disk full"))), [])
        .assert_state(|w| {
            assert!(w.is_open() && !w.is_saving());
            assert_eq!(w.banner(), Some("disk full"));
            assert_eq!(w.save_label(), "Save Profile");
            assert!(w.save_enabled(true));
        })
        .step(
            save("Game", &[]),
            [E::SaveDraft {
                name: "Game".into(),
            }],
        )
        .assert_state(|w| assert_eq!(w.banner(), None));
}

#[test]
fn a_save_failure_without_a_message_uses_the_fallback() {
    let _ = at_review()
        .step(
            save("Game", &[]),
            [E::SaveDraft {
                name: "Game".into(),
            }],
        )
        .step(I::SaveFinished(Err(error("  "))), [])
        .assert_state(|w| {
            assert!(!w.is_saving());
            assert_eq!(w.banner(), Some(SAVE_FAILED));
            assert_eq!(SAVE_FAILED, "Failed to save the profile.");
        });
}

#[test]
fn a_collision_banner_wins_over_a_save_error() {
    let _ = at_review()
        .step(
            save("Game", &[]),
            [E::SaveDraft {
                name: "Game".into(),
            }],
        )
        .step(I::SaveFinished(Err(error("disk full"))), [])
        .step(save("Taken", &["Taken"]), [])
        .assert_state(|w| assert!(w.banner().is_some_and(|b| b.contains("already exists"))));
}

#[test]
fn unsolicited_save_and_dismiss_answers_are_ignored() {
    let _ = at_review()
        .step(I::SaveFinished(Ok("Game".into())), [])
        .step(I::Dismissed(Ok(())), [])
        .assert_state(|w| assert!(w.is_open()));
}

#[test]
fn skip_dismisses_then_closes_without_a_name() {
    let _ = open()
        .step(I::Skip, [E::DismissOnboarding])
        .step(I::Skip, [])
        .step(I::Next { method: ProtonRun }, [])
        .step(I::Dismissed(Ok(())), [E::Close { created: None }])
        .assert_state(|w| assert!(!w.is_open()));
}

#[test]
fn a_failed_skip_dismiss_still_closes() {
    let _ = open().step(I::Skip, [E::DismissOnboarding]).step(
        I::Dismissed(Err(error("nope"))),
        [E::Close { created: None }],
    );
}

#[test]
fn save_enabled_needs_review_and_complete_fields() {
    let _ = open().assert_state(|w| assert!(!w.save_enabled(true)));
    let _ = at_review().assert_state(|w| {
        assert!(w.save_enabled(true));
        assert!(!w.save_enabled(false));
    });
}

#[test]
fn reopening_resets_the_wizard() {
    let _ = at_review()
        .step(finished(1, Ok(live(0))), [])
        .step(save("Taken", &["Taken"]), [])
        .step(I::Open { seed: None }, [cache(2), check(2)])
        .assert_state(|w| {
            assert_eq!(w.stage(), S::IdentityGame);
            assert!(w.banner().is_none() && w.readiness().snapshot.is_none());
        });
}

fn saving() -> Script<OnboardingWizard> {
    at_review().step(
        save("Game", &[]),
        [E::SaveDraft {
            name: "Game".into(),
        }],
    )
}

#[test]
fn back_next_and_skip_are_ignored_while_saving() {
    let _ = saving()
        .assert_state(|w| assert!(w.is_busy() && !w.can_go_back()))
        .step(I::Back { method: ProtonRun }, [])
        .step(I::Next { method: ProtonRun }, [])
        .step(I::Skip, [])
        .assert_state(|w| {
            assert_eq!(w.stage(), S::Review);
            assert!(w.is_saving());
        })
        .step(I::SaveFinished(Ok("Game".into())), [E::DismissOnboarding])
        .assert_state(|w| assert!(w.is_busy() && !w.can_go_back()))
        .step(I::Back { method: ProtonRun }, [])
        .assert_state(|w| assert_eq!(w.stage(), S::Review));
}

#[test]
fn back_is_ignored_while_a_skip_dismisses() {
    let _ = at_review()
        .step(I::Skip, [E::DismissOnboarding])
        .assert_state(|w| assert!(w.is_busy() && !w.is_saving() && !w.can_go_back()))
        .step(I::Back { method: ProtonRun }, [])
        .assert_state(|w| assert_eq!(w.stage(), S::Review));
}

#[test]
fn open_is_ignored_while_a_save_is_in_flight() {
    let _ = saving()
        .step(I::Open { seed: None }, [])
        .assert_state(|w| assert!(w.is_saving() && w.stage() == S::Review))
        .step(I::SaveFinished(Ok("Game".into())), [E::DismissOnboarding])
        .step(I::Open { seed: None }, [])
        .step(
            I::Dismissed(Ok(())),
            [E::Close {
                created: Some("Game".into()),
            }],
        )
        .step(I::Open { seed: None }, [cache(2), check(2)]);
}
