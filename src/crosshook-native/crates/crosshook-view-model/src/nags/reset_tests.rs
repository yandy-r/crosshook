//! YAN-2827: a persisted dismissal asked for while a reset runs, and a probe
//! that fails right after a reset. Both orders of every pair of answers.

use super::tests_support::{everything, ids, load};
use super::*;
use crate::testing::Script;
use crate::ServiceErrorKind;

fn read_only() -> ServiceError {
    ServiceError::new(ServiceErrorKind::Io, "settings.toml is read-only")
}

fn mangohud() -> NagId {
    NagId::Tool("mangohud".to_owned())
}

fn gamemode() -> NagId {
    NagId::Tool("gamemode".to_owned())
}

/// Starts a reset over `inputs`.
fn resetting_over(inputs: NagInputs) -> NagRegistry {
    let mut vm = NagRegistry::default();
    load(&mut vm, inputs);
    assert_eq!(
        vm.reduce(Intent::ResetDismissals),
        vec![Effect::ResetDismissals]
    );
    assert!(vm.is_resetting());
    vm
}

/// A reset running over a persisted `gamemode` dismissal (the service keeps
/// tool rows, so the tool comes back from the shown inputs).
fn resetting() -> NagRegistry {
    let mut dismissed = everything(true, true);
    dismissed.persisted_dismissals.insert("gamemode".to_owned());
    resetting_over(dismissed)
}

/// A reset running over persisted umu and Steam Deck dismissals: the service
/// removed both guidances from the shown inputs.
fn resetting_legacy() -> NagRegistry {
    let mut dismissed = everything(true, true);
    dismissed.readiness.umu = None;
    dismissed.readiness.deck_caveats = None;
    dismissed
        .persisted_dismissals
        .extend(["umu_run".to_owned(), "steam_deck_caveats".to_owned()]);
    resetting_over(dismissed)
}

#[test]
fn a_dismissal_during_a_reset_hides_at_once_and_is_written_after_the_reset() {
    let mut vm = resetting();
    // Asked while the reset runs: hidden now, no write yet (a write now could
    // land before the reset and be cleared by it).
    assert!(vm.reduce(Intent::Dismiss(mangohud())).is_empty());
    assert!(!ids(&vm.nags_for(Surface::HostTools, None)).contains(&mangohud()));
    assert!(!vm.can_reset());
    // The reset answers: the queued write starts with the post-reset probe,
    // and the nag stays hidden through the reset.
    assert_eq!(
        vm.reduce(Intent::DismissalsReset(Ok(()))),
        vec![Effect::Load(2), Effect::Dismiss(mangohud())]
    );
    assert!(!ids(&vm.nags_for(Surface::HostTools, None)).contains(&mangohud()));
    assert!(
        ids(&vm.nags_for(Surface::HostTools, None)).contains(&gamemode()),
        "the other tips are restored"
    );
    assert!(!vm.can_reset(), "the queued write is in flight");
    vm.reduce(Intent::Dismissed(mangohud(), Ok(())));
    vm.reduce(Intent::Loaded(2, Ok(everything(true, true))));
    assert!(!ids(&vm.nags_for(Surface::HostTools, None)).contains(&mangohud()));
    assert!(vm.can_reset());
}

#[test]
fn a_queued_dismissal_whose_write_fails_comes_back_with_its_error() {
    // Probe answer first, then the write.
    let mut vm = resetting();
    vm.reduce(Intent::Dismiss(mangohud()));
    vm.reduce(Intent::DismissalsReset(Ok(())));
    vm.reduce(Intent::Loaded(2, Ok(everything(true, true))));
    vm.reduce(Intent::Dismissed(mangohud(), Err(read_only())));
    assert_eq!(vm.dismiss_error(), Some((mangohud(), &read_only())));
    assert!(ids(&vm.nags_for(Surface::HostTools, None)).contains(&mangohud()));

    // The write first, then the probe.
    let mut vm = resetting();
    vm.reduce(Intent::Dismiss(mangohud()));
    vm.reduce(Intent::DismissalsReset(Ok(())));
    vm.reduce(Intent::Dismissed(mangohud(), Err(read_only())));
    assert_eq!(vm.dismiss_error(), Some((mangohud(), &read_only())));
    vm.reduce(Intent::Loaded(2, Ok(everything(true, true))));
    assert!(ids(&vm.nags_for(Surface::HostTools, None)).contains(&mangohud()));
}

#[test]
fn a_dismissal_queued_behind_a_failed_reset_is_still_written() {
    let mut vm = resetting();
    vm.reduce(Intent::Dismiss(mangohud()));
    assert_eq!(
        vm.reduce(Intent::DismissalsReset(Err(read_only()))),
        vec![Effect::Dismiss(mangohud())]
    );
    assert_eq!(vm.reset_error(), Some(&read_only()));
    assert!(!ids(&vm.nags_for(Surface::HostTools, None)).contains(&mangohud()));
    vm.reduce(Intent::Dismissed(mangohud(), Ok(())));
    assert!(vm.dismiss_error().is_none());
    assert!(!ids(&vm.nags_for(Surface::HostTools, None)).contains(&mangohud()));
}

#[test]
fn a_session_only_dismissal_during_a_reset_is_not_queued() {
    let mut inside = everything(false, false);
    inside.platform.gamescope = true;
    inside.persisted_dismissals.insert("umu_run".to_owned());
    let mut vm = NagRegistry::default();
    load(&mut vm, inside);
    vm.reduce(Intent::ResetDismissals);
    assert!(vm
        .reduce(Intent::Dismiss(NagId::GamescopeSession))
        .is_empty());
    assert_eq!(
        vm.reduce(Intent::DismissalsReset(Ok(()))),
        vec![Effect::Load(2)]
    );
    assert!(!vm.gamescope_banner());
}

#[test]
fn a_failed_probe_after_a_reset_offers_a_retry_until_a_probe_succeeds() {
    let broken = ServiceError::new(ServiceErrorKind::Io, "readiness probe failed");
    let script = Script::new(resetting_legacy())
        .step(Intent::DismissalsReset(Ok(())), [Effect::Load(2)])
        .assert_state(|vm| assert!(!vm.needs_retry(), "the probe is still running"))
        .step(Intent::Loaded(2, Err(broken.clone())), [])
        .assert_state(|vm| {
            assert!(vm.needs_retry());
            // The stale inputs lack the guidance the service had removed.
            assert!(vm.nags_for(Surface::Library, None).is_empty());
        })
        // The retry is a plain reload; while it runs no second retry is offered.
        .step(Intent::Reload, [Effect::Load(3)])
        .assert_state(|vm| assert!(!vm.needs_retry()))
        .step(Intent::Loaded(3, Err(broken.clone())), [])
        .assert_state(|vm| assert!(vm.needs_retry(), "still offered after a second failure"))
        // ClearErrors (a toast elsewhere) does not drop it.
        .step(Intent::ClearErrors, [])
        .assert_state(|vm| assert!(vm.needs_retry()))
        .step(Intent::Reload, [Effect::Load(4)])
        .step(Intent::Loaded(4, Ok(everything(true, true))), [])
        .assert_state(|vm| {
            assert!(!vm.needs_retry());
            assert_eq!(
                ids(&vm.nags_for(Surface::Library, None)),
                [NagId::UmuInstall, NagId::SteamDeckCaveats]
            );
        });
    script.into_inner();
}

#[test]
fn a_failed_probe_without_a_reset_offers_no_retry() {
    let mut vm = NagRegistry::default();
    load(&mut vm, everything(false, true));
    let [Effect::Load(id)] = vm.reduce(Intent::Reload)[..] else {
        panic!("probe");
    };
    vm.reduce(Intent::Loaded(
        id,
        Err(ServiceError::new(ServiceErrorKind::Io, "probe failed")),
    ));
    assert!(vm.load_error().is_some());
    assert!(!vm.needs_retry());
}

#[test]
fn a_stale_probe_answer_does_not_clear_the_retry() {
    let broken = ServiceError::new(ServiceErrorKind::Io, "readiness probe failed");
    let mut vm = resetting_legacy();
    vm.reduce(Intent::DismissalsReset(Ok(())));
    vm.reduce(Intent::Loaded(2, Err(broken)));
    vm.reduce(Intent::Reload);
    // The answer to the probe the reset replaced arrives late: ignored.
    vm.reduce(Intent::Loaded(2, Ok(everything(true, true))));
    vm.reduce(Intent::Loaded(
        3,
        Err(ServiceError::new(ServiceErrorKind::Io, "again")),
    ));
    assert!(vm.needs_retry());
}

/// One user action or service answer, for the ordering property.
#[derive(Debug, Clone)]
enum Step {
    Dismiss(usize),
    Reset,
    /// Answers the oldest outstanding reset (`true`: success).
    AnswerReset(bool),
    /// Answers an outstanding dismissal write (index into them; `true`:
    /// success).
    AnswerDismiss(usize, bool),
}

fn step() -> impl proptest::strategy::Strategy<Value = Step> {
    use proptest::prelude::*;
    prop_oneof![
        (0usize..3).prop_map(Step::Dismiss),
        Just(Step::Reset),
        any::<bool>().prop_map(Step::AnswerReset),
        (0usize..4, any::<bool>()).prop_map(|(i, ok)| Step::AnswerDismiss(i, ok)),
    ]
}

proptest::proptest! {
    /// In any order of dismissals, resets and their answers: no dismissal
    /// write starts while a reset runs, no reset starts over a write in
    /// flight, and a nag stays hidden while its write is queued or in flight.
    #[test]
    fn no_dismissal_write_overlaps_a_reset(steps in proptest::collection::vec(step(), 0..40)) {
        let ids = [mangohud(), gamemode(), NagId::UmuInstall];
        let mut vm = NagRegistry::default();
        load(&mut vm, everything(true, true));
        let mut reset_outstanding = false;
        let mut writes: Vec<NagId> = Vec::new();
        for step in steps {
            let effects = match step {
                Step::Dismiss(i) => vm.reduce(Intent::Dismiss(ids[i].clone())),
                Step::Reset => vm.reduce(Intent::ResetDismissals),
                Step::AnswerReset(ok) if reset_outstanding => {
                    reset_outstanding = false;
                    let result = if ok { Ok(()) } else { Err(read_only()) };
                    vm.reduce(Intent::DismissalsReset(result))
                }
                Step::AnswerDismiss(i, ok) if !writes.is_empty() => {
                    let id = writes.remove(i % writes.len());
                    let result = if ok { Ok(()) } else { Err(read_only()) };
                    vm.reduce(Intent::Dismissed(id, result))
                }
                _ => Vec::new(),
            };
            for effect in effects {
                match effect {
                    Effect::ResetDismissals => {
                        proptest::prop_assert!(writes.is_empty(), "a reset started over an in-flight write");
                        reset_outstanding = true;
                    }
                    Effect::Dismiss(id) => {
                        proptest::prop_assert!(!reset_outstanding, "a write started during a reset");
                        writes.push(id);
                    }
                    Effect::Load(id) => {
                        vm.reduce(Intent::Loaded(id, Ok(everything(true, true))));
                    }
                    Effect::RefreshPlatform(_) => {}
                }
            }
            // A nag hidden while its write is outstanding or queued stays hidden.
            for id in &writes {
                proptest::prop_assert!(!ids_on_host_tools(&vm).contains(id));
            }
        }
    }
}

fn ids_on_host_tools(vm: &NagRegistry) -> Vec<NagId> {
    ids(&vm.nags_for(Surface::HostTools, None))
}

#[test]
fn is_dismissed_follows_session_persisted_and_failed_dismissals() {
    let mut persisted = everything(true, true);
    persisted
        .persisted_dismissals
        .insert("steam_deck_caveats".to_owned());
    let mut vm = NagRegistry::default();
    assert!(
        !vm.is_dismissed(&NagId::UmuInstall),
        "nothing before a probe"
    );
    load(&mut vm, persisted);
    assert!(vm.is_dismissed(&NagId::SteamDeckCaveats), "persisted");
    assert!(!vm.is_dismissed(&NagId::UmuInstall));
    vm.reduce(Intent::Dismiss(NagId::UmuInstall));
    assert!(
        vm.is_dismissed(&NagId::UmuInstall),
        "hidden while the write runs"
    );
    vm.reduce(Intent::Dismissed(NagId::UmuInstall, Err(read_only())));
    assert!(
        !vm.is_dismissed(&NagId::UmuInstall),
        "back after a failed write"
    );
    vm.reduce(Intent::ResetDismissals);
    vm.reduce(Intent::DismissalsReset(Ok(())));
    assert!(
        !vm.is_dismissed(&NagId::SteamDeckCaveats),
        "restored by a reset"
    );
}
