//! Answers that arrive late or after the draft moved on: a cache read of an earlier opening, and
//! the save-error banner after the draft changed.

use super::*;
use crate::launch::LaunchMethod::ProtonRun;
use crate::testing::Script;
use crate::{ServiceError, ServiceErrorKind};
use OnboardingEffect as E;
use OnboardingIntent as I;
use OnboardingStage as S;

fn request(id: u64) -> RequestId {
    RequestId(id)
}

fn snapshot(failures: usize) -> ReadinessSnapshot {
    ReadinessSnapshot {
        critical_failures: failures,
        ..ReadinessSnapshot::default()
    }
}

fn cached(id: u64, failures: usize) -> I {
    I::CachedLoaded {
        request: request(id),
        result: Ok(Some(snapshot(failures))),
    }
}

fn open_effects(id: u64) -> [E; 2] {
    [
        E::LoadCachedSnapshot {
            request: request(id),
        },
        E::CheckReadiness {
            request: request(id),
        },
    ]
}

#[test]
fn a_cache_read_of_an_earlier_opening_is_dropped() {
    let _ = Script::new(OnboardingWizard::default())
        .step(I::Open { seed: None }, open_effects(1))
        .step(I::Open { seed: None }, open_effects(2))
        .step(cached(1, 3), [])
        .assert_state(|w| assert!(w.readiness().snapshot.is_none(), "the old read is dropped"))
        .step(cached(2, 1), [])
        .assert_state(|w| {
            assert_eq!(
                w.readiness().snapshot.map(|s| s.critical_failures),
                Some(1),
                "this opening's read is kept"
            );
        });
}

#[test]
fn a_cache_read_after_the_probe_answered_is_still_kept() {
    let _ = Script::new(OnboardingWizard::default())
        .step(I::Open { seed: None }, open_effects(1))
        .step(
            I::ChecksFinished {
                request: request(1),
                result: Err(ServiceError::new(ServiceErrorKind::Internal, "probe broke")),
            },
            [],
        )
        .step(cached(1, 2), [])
        .assert_state(|w| assert!(w.readiness().snapshot.is_some() && w.readiness().is_stale));
}

#[test]
fn a_cache_read_after_the_wizard_was_abandoned_is_dropped() {
    let _ = Script::new(OnboardingWizard::default())
        .step(I::Open { seed: None }, open_effects(1))
        .step(I::Abandon, [])
        .step(cached(1, 2), [])
        .step(I::Open { seed: None }, open_effects(2))
        .step(cached(1, 2), [])
        .assert_state(|w| assert!(w.readiness().snapshot.is_none()));
}

fn failed_save() -> Script<OnboardingWizard> {
    let mut script =
        Script::new(OnboardingWizard::default()).step(I::Open { seed: None }, open_effects(1));
    for _ in 0..4 {
        script = script.step(I::Next { method: ProtonRun }, []);
    }
    script
        .step(
            I::Save {
                name: "Game".into(),
                existing_names: Vec::new(),
                ready: true,
            },
            [E::SaveDraft {
                name: "Game".into(),
            }],
        )
        .step(
            I::SaveFinished(Err(ServiceError::new(
                ServiceErrorKind::Internal,
                "Executable Path: required",
            ))),
            [],
        )
        .assert_state(|w| {
            assert_eq!(w.stage(), S::Review);
            assert_eq!(w.banner(), Some("Executable Path: required"));
        })
}

#[test]
fn editing_the_draft_clears_a_save_error() {
    let _ = failed_save()
        .step(I::DraftEdited, [])
        .assert_state(|w| assert_eq!(w.banner(), None));
}

#[test]
fn editing_the_draft_keeps_the_duplicate_name_banner_for_the_name_edit_to_clear() {
    let mut script =
        Script::new(OnboardingWizard::default()).step(I::Open { seed: None }, open_effects(1));
    for _ in 0..4 {
        script = script.step(I::Next { method: ProtonRun }, []);
    }
    let _ = script
        .step(
            I::Save {
                name: "Taken".into(),
                existing_names: vec!["Taken".into()],
                ready: true,
            },
            [],
        )
        .step(I::DraftEdited, [])
        .assert_state(|w| assert!(w.banner().is_some_and(|b| b.contains("already exists"))))
        .step(I::NameEdited, [])
        .assert_state(|w| assert_eq!(w.banner(), None));
}

#[test]
fn a_draft_edit_while_closed_does_nothing() {
    let _ = Script::new(OnboardingWizard::default())
        .step(I::DraftEdited, [])
        .assert_state(|w| assert!(!w.is_open()));
}
