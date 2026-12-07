//! [`super::uncovered_after_keep_mine`]: which held changes a landed
//! "Keep my changes" merge already covers, alone and on the machine.

use proptest::prelude::*;

use super::super::effects::AutosaveEffect;
use super::super::events::{AutosaveEvent, ConflictResolution, ExternalChange, ProfileChangeKind};
use super::super::policy::AutosavePolicy;
use super::super::state::{AutosaveInstant, AutosaveScope, AutosaveSection, RevisionHash, SaveId};
use super::super::ProfileAutosave;
use super::uncovered_after_keep_mine;
use crate::launch::LaunchMethod;

const NAME: &str = "Test Game";

fn rev(hash: &str) -> RevisionHash {
    RevisionHash::new(hash)
}

fn ms(n: u64) -> AutosaveInstant {
    AutosaveInstant::from_millis(n)
}

fn change(reason: ProfileChangeKind, revision: &str) -> ExternalChange {
    ExternalChange {
        profile_name: Some(NAME.to_owned()),
        reason,
        revision: Some(rev(revision)),
        origin_save_id: None,
    }
}

fn saved(revision: &str) -> ExternalChange {
    change(ProfileChangeKind::Saved, revision)
}

fn echo(write: SaveId, revision: &str) -> ExternalChange {
    ExternalChange {
        origin_save_id: Some(write),
        ..saved(revision)
    }
}

fn resync() -> ExternalChange {
    ExternalChange {
        profile_name: None,
        reason: ProfileChangeKind::Resync,
        revision: None,
        origin_save_id: None,
    }
}

const WRITE: SaveId = SaveId::from_parts(7, 3);

#[test]
fn changes_before_the_echo_are_covered_and_changes_after_it_are_not() {
    let deferred = vec![
        saved("foreign-1"),
        saved("foreign-2"),
        echo(WRITE, "merged"),
        saved("later"),
    ];
    assert_eq!(
        uncovered_after_keep_mine(deferred, WRITE, Some(&rev("merged"))),
        vec![echo(WRITE, "merged"), saved("later")]
    );
}

#[test]
fn without_the_echo_every_held_content_change_came_before_the_merge() {
    let deferred = vec![
        saved("foreign-1"),
        change(ProfileChangeKind::PresetApplied, "foreign-2"),
    ];
    assert!(uncovered_after_keep_mine(deferred, WRITE, Some(&rev("merged"))).is_empty());
}

#[test]
fn a_change_holding_the_merged_file_is_covered_after_the_echo_too() {
    let deferred = vec![echo(WRITE, "merged"), saved("merged"), saved("other")];
    assert_eq!(
        uncovered_after_keep_mine(deferred, WRITE, Some(&rev("merged"))),
        vec![echo(WRITE, "merged"), saved("other")]
    );
}

#[test]
fn a_write_that_did_not_land_covers_nothing() {
    let deferred = vec![saved("foreign-1"), echo(WRITE, "merged")];
    assert_eq!(
        uncovered_after_keep_mine(deferred.clone(), WRITE, None),
        deferred
    );
}

#[test]
fn deletes_renames_resyncs_and_broadcasts_are_never_covered() {
    let broadcast = ExternalChange {
        profile_name: None,
        ..saved("all")
    };
    let renamed = ExternalChange {
        profile_name: Some("Renamed".to_owned()),
        reason: ProfileChangeKind::Renamed {
            from: NAME.to_owned(),
        },
        revision: Some(rev("renamed")),
        origin_save_id: None,
    };
    let deleted = ExternalChange {
        revision: None,
        ..change(ProfileChangeKind::Deleted, "gone")
    };
    let deferred = vec![deleted, renamed, resync(), broadcast];
    assert_eq!(
        uncovered_after_keep_mine(deferred.clone(), WRITE, Some(&rev("merged"))),
        deferred
    );
}

#[test]
fn another_writes_echo_does_not_mark_the_merge() {
    let other = SaveId::from_parts(9, 1);
    let deferred = vec![saved("foreign-1"), echo(other, "x"), saved("foreign-2")];
    // No echo of `WRITE`: all of it came before the merge's own event.
    assert!(uncovered_after_keep_mine(deferred, WRITE, Some(&rev("merged"))).is_empty());
}

fn arb_change() -> impl Strategy<Value = ExternalChange> {
    let reason = prop_oneof![
        Just(ProfileChangeKind::Saved),
        Just(ProfileChangeKind::PresetApplied),
        Just(ProfileChangeKind::RolledBack),
        Just(ProfileChangeKind::Deleted),
        Just(ProfileChangeKind::Resync),
        Just(ProfileChangeKind::Renamed { from: "Old".into() }),
    ];
    (reason, prop::option::of(0_u8..4), any::<bool>()).prop_map(|(reason, revision, named)| {
        ExternalChange {
            profile_name: named.then(|| NAME.to_owned()),
            reason,
            revision: revision.map(|n| rev(&format!("r{n}"))),
            origin_save_id: None,
        }
    })
}

proptest! {
    /// The result keeps bus order, keeps the echo and every change after it
    /// that differs from the merged file, and drops only content changes.
    #[test]
    fn replay_is_an_ordered_subset_that_keeps_every_later_differing_change(
        before in prop::collection::vec(arb_change(), 0..6),
        after in prop::collection::vec(arb_change(), 0..6),
        with_echo in any::<bool>(),
    ) {
        let committed = rev("r0");
        let mut deferred = before.clone();
        if with_echo {
            deferred.push(echo(WRITE, "r0"));
            deferred.extend(after.iter().cloned());
        }
        let kept = uncovered_after_keep_mine(deferred.clone(), WRITE, Some(&committed));

        // An ordered subsequence of the input.
        let mut rest = deferred.iter();
        for change in &kept {
            prop_assert!(rest.any(|candidate| candidate == change));
        }
        // Only named content changes are ever dropped.
        let dropped: Vec<_> = deferred.iter().filter(|c| !kept.contains(c)).collect();
        for change in dropped {
            prop_assert!(change.profile_name.is_some());
            let never_covered = matches!(
                change.reason,
                ProfileChangeKind::Deleted
                    | ProfileChangeKind::Resync
                    | ProfileChangeKind::Renamed { .. }
            );
            prop_assert!(!never_covered);
        }
        if with_echo {
            prop_assert!(kept.contains(&echo(WRITE, "r0")));
            for change in &after {
                if change.revision.as_ref() != Some(&committed) {
                    prop_assert!(kept.contains(change));
                }
            }
        }
        // A write that did not land replays everything.
        prop_assert_eq!(uncovered_after_keep_mine(deferred.clone(), WRITE, None), deferred);
    }
}

/// A machine in conflict whose "Keep my changes" write runs while the user
/// edits again; returns the machine and the write's id.
fn keep_mine_with_a_pending_edit() -> (ProfileAutosave, SaveId) {
    let scope = AutosaveScope::saved(NAME, LaunchMethod::ProtonRun);
    let mut vm = ProfileAutosave::with_policy(scope, Some(rev("r0")), AutosavePolicy::default());
    let edit = |vm: &mut ProfileAutosave, revision: &str, at: u64| {
        vm.apply(
            AutosaveEvent::Edit {
                section: AutosaveSection::ProfileDraft,
                revision: rev(revision),
            },
            ms(at),
        )
    };
    let _ = edit(&mut vm, "local-1", 0);
    let _ = vm.apply(AutosaveEvent::ExternalChange(saved("foreign-1")), ms(10));
    let effects = vm.apply(
        AutosaveEvent::ResolveConflict(ConflictResolution::KeepMine),
        ms(20),
    );
    let id = effects
        .iter()
        .find_map(|effect| match effect {
            AutosaveEffect::Save(request) => Some(request.id),
            _ => None,
        })
        .expect("Keep my changes writes");
    // An edit typed while the merge runs is still pending when it lands.
    let _ = edit(&mut vm, "local-2", 30);
    let _ = vm.apply(
        AutosaveEvent::SaveSucceeded {
            id,
            committed_rev: rev("merged"),
        },
        ms(40),
    );
    (vm, id)
}

fn replay(vm: &mut ProfileAutosave, changes: Vec<ExternalChange>) -> bool {
    changes.into_iter().any(|change| {
        vm.apply(AutosaveEvent::ExternalChange(change), ms(50))
            .iter()
            .any(|effect| matches!(effect, AutosaveEffect::ShowConflict(_)))
    })
}

#[test]
fn a_covered_change_raises_no_second_conflict() {
    let (mut vm, id) = keep_mine_with_a_pending_edit();
    let deferred = vec![saved("foreign-2"), echo(id, "merged")];
    let kept = uncovered_after_keep_mine(deferred, id, Some(&rev("merged")));
    assert!(!replay(&mut vm, kept), "the merge already holds foreign-2");
}

#[test]
fn the_unfiltered_replay_raised_the_spurious_conflict() {
    // The behaviour before YAN-2825, kept as the contrast the fix removes.
    let (mut vm, id) = keep_mine_with_a_pending_edit();
    assert!(replay(
        &mut vm,
        vec![saved("foreign-2"), echo(id, "merged")]
    ));
}

#[test]
fn a_change_after_the_merge_still_conflicts() {
    let (mut vm, id) = keep_mine_with_a_pending_edit();
    let deferred = vec![saved("foreign-2"), echo(id, "merged"), saved("foreign-3")];
    let kept = uncovered_after_keep_mine(deferred, id, Some(&rev("merged")));
    assert!(replay(&mut vm, kept), "foreign-3 landed after the merge");
}

#[test]
fn a_delete_before_the_merge_still_reaches_the_machine() {
    let (mut vm, id) = keep_mine_with_a_pending_edit();
    let deleted = ExternalChange {
        revision: None,
        ..change(ProfileChangeKind::Deleted, "gone")
    };
    let kept = uncovered_after_keep_mine(vec![deleted.clone()], id, Some(&rev("merged")));
    assert_eq!(kept, vec![deleted]);
    assert!(replay(&mut vm, kept), "delete recovery is unchanged");
}

#[test]
fn a_second_keep_mine_covers_its_own_earlier_changes_only() {
    let (mut vm, first) = keep_mine_with_a_pending_edit();
    // foreign-3 lands after the first merge: a conflict, resolved again.
    let kept = uncovered_after_keep_mine(
        vec![echo(first, "merged"), saved("foreign-3")],
        first,
        Some(&rev("merged")),
    );
    assert!(replay(&mut vm, kept));
    let effects = vm.apply(
        AutosaveEvent::ResolveConflict(ConflictResolution::KeepMine),
        ms(60),
    );
    let second = effects
        .iter()
        .find_map(|effect| match effect {
            AutosaveEffect::Save(request) => Some(request.id),
            _ => None,
        })
        .expect("the second Keep my changes writes");
    let _ = vm.apply(
        AutosaveEvent::Edit {
            section: AutosaveSection::ProfileDraft,
            revision: rev("local-3"),
        },
        ms(70),
    );
    let _ = vm.apply(
        AutosaveEvent::SaveSucceeded {
            id: second,
            committed_rev: rev("merged-2"),
        },
        ms(80),
    );
    let kept = uncovered_after_keep_mine(
        vec![
            saved("foreign-4"),
            echo(second, "merged-2"),
            saved("foreign-5"),
        ],
        second,
        Some(&rev("merged-2")),
    );
    assert_eq!(kept, vec![echo(second, "merged-2"), saved("foreign-5")]);
    assert!(
        replay(&mut vm, kept),
        "foreign-5 landed after the second merge"
    );
}
