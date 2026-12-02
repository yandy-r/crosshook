//! `GoToStage` and `Abandon`: jumping between stages from a required-field row or an editor
//! focus request, and the host closing the modal under the wizard.

use super::*;
use crate::launch::LaunchMethod::{Native, ProtonRun};
use crate::testing::Script;
use OnboardingEffect as E;
use OnboardingIntent as I;
use OnboardingStage as S;

fn request(id: u64) -> RequestId {
    RequestId(id)
}

fn open() -> Script<OnboardingWizard> {
    Script::new(OnboardingWizard::default()).step(
        I::Open { seed: None },
        [
            E::LoadCachedSnapshot {
                request: request(1),
            },
            E::CheckReadiness {
                request: request(1),
            },
        ],
    )
}

fn go(stage: S, method: LaunchMethod) -> I {
    I::GoToStage { stage, method }
}

#[test]
fn go_to_stage_jumps_both_ways_in_one_step() {
    let _ = open()
        .step(go(S::Media, ProtonRun), [])
        .assert_state(|w| assert_eq!(w.stage(), S::Media))
        .step(go(S::Review, ProtonRun), [])
        .assert_state(|w| assert_eq!(w.stage(), S::Review))
        .step(go(S::IdentityGame, ProtonRun), [])
        .assert_state(|w| assert_eq!(w.stage(), S::IdentityGame));
}

#[test]
fn go_to_stage_refuses_the_trainer_stage_of_a_native_launch() {
    let _ = open()
        .step(go(S::Trainer, Native), [])
        .assert_state(|w| assert_eq!(w.stage(), S::IdentityGame))
        .step(go(S::Trainer, ProtonRun), [])
        .assert_state(|w| assert_eq!(w.stage(), S::Trainer));
}

#[test]
fn go_to_stage_is_ignored_while_a_save_or_dismiss_is_in_flight() {
    let save = I::Save {
        name: "Game".into(),
        existing_names: Vec::new(),
        ready: true,
    };
    let _ = open()
        .step(go(S::Review, ProtonRun), [])
        .step(
            save,
            [E::SaveDraft {
                name: "Game".into(),
            }],
        )
        .step(go(S::Runtime, ProtonRun), [])
        .assert_state(|w| assert_eq!(w.stage(), S::Review, "saving"));
    let _ = open()
        .step(I::Skip, [E::DismissOnboarding])
        .step(go(S::Runtime, ProtonRun), [])
        .assert_state(|w| assert_eq!(w.stage(), S::IdentityGame, "dismissing"));
}

#[test]
fn go_to_stage_does_nothing_on_a_closed_wizard() {
    let _ = Script::new(OnboardingWizard::default())
        .step(go(S::Runtime, ProtonRun), [])
        .assert_state(|w| assert!(!w.is_open() && w.stage() == S::IdentityGame));
}

#[test]
fn abandon_closes_without_dismissing_onboarding_and_drops_late_answers() {
    let snapshot = ReadinessSnapshot {
        checked_at: Some("10:00".into()),
        ..ReadinessSnapshot::default()
    };
    let _ = open()
        .step(go(S::Runtime, ProtonRun), [])
        .step(I::Abandon, [])
        .assert_state(|w| {
            assert!(!w.is_open());
            assert_eq!(w.stage(), S::IdentityGame);
            assert!(w.readiness().snapshot.is_none() && !w.readiness().is_running);
        })
        .step(
            I::ChecksFinished {
                request: request(1),
                result: Ok(snapshot.clone()),
            },
            [],
        )
        .assert_state(|w| assert!(w.readiness().snapshot.is_none(), "dropped"))
        .step(I::Skip, [])
        .step(I::Dismissed(Ok(())), []);
}

#[test]
fn abandon_drops_an_in_flight_save_and_reopening_starts_fresh() {
    let _ = open()
        .step(go(S::Review, ProtonRun), [])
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
        .step(I::Abandon, [])
        .assert_state(|w| assert!(!w.is_open() && !w.is_busy()))
        .step(I::SaveFinished(Ok("Game".into())), [])
        .step(
            I::Open { seed: None },
            [
                E::LoadCachedSnapshot {
                    request: request(2),
                },
                E::CheckReadiness {
                    request: request(2),
                },
            ],
        )
        .assert_state(|w| {
            assert!(w.is_open() && !w.is_busy());
            assert_eq!(w.stage(), S::IdentityGame);
        });
}
