use super::*;
use crate::launch::{DependencyStatus, RepairStatus, RestoreState};
use crate::testing::Script;

fn scope() -> GateScope {
    GateScope {
        profile_name: "Example".into(),
        prefix_path: "/fixture/pfx".into(),
        required_packages: vec!["vcrun2022".into()],
        ..GateScope::default()
    }
}

fn snapshot(state: Option<RestoreState>, busy: bool) -> Snapshot {
    Snapshot {
        repair: Some(RepairStatus {
            required: state.is_some(),
            state,
            last_error: (state == Some(RestoreState::Failed)).then(|| "Restore failed".into()),
            in_progress: busy,
            repair_proton: None,
        }),
        tool: Some("Winetricks".into()),
        packages: vec![package(DependencyState::Missing, 1)],
        packages_known: true,
        loaded: true,
        ..Snapshot::default()
    }
}

fn package(state: DependencyState, checked_at: i64) -> ObservedDependency {
    ObservedDependency {
        status: DependencyStatus {
            package_name: "vcrun2022".into(),
            state,
        },
        checked_at: Some(checked_at),
    }
}

fn load(read_id: u64) -> Effect {
    Effect::Load {
        generation: 1,
        read_id,
        scope: scope(),
    }
}

fn loaded(read_id: u64, snapshot: Snapshot) -> Intent {
    Intent::Loaded {
        generation: 1,
        read_id,
        snapshot,
    }
}

fn run(action: Action) -> Intent {
    Intent::Run {
        generation: 1,
        action,
    }
}

#[test]
fn one_click_during_an_external_job_cannot_start_an_install() {
    let action = Action::Install(vec!["vcrun2022".into()]);
    let _ = Script::new(PrefixDeps::default())
        .step(Intent::Scope(scope()), [load(1)])
        .step(loaded(1, snapshot(Some(RestoreState::Pending), true)), [])
        .assert_state(|panel| {
            assert!(panel.busy());
            assert_eq!(panel.repair_prompt(), None);
            assert!(!panel.allows(&Action::Check));
        })
        .step(run(action.clone()), [])
        .step(Intent::Refresh, [load(2)])
        .step(loaded(2, snapshot(None, false)), [])
        .step(
            run(action.clone()),
            [Effect::Run {
                generation: 1,
                action,
                scope: scope(),
            }],
        );
}

#[test]
fn journal_and_recovery_states_and_a_completion_refresh() {
    let mut restored = snapshot(None, false);
    restored.recovery = Some(Recovery::Restored);
    let _ = Script::new(PrefixDeps::default())
        .step(Intent::Scope(scope()), [load(1)])
        .step(loaded(1, snapshot(Some(RestoreState::Pending), false)), [])
        .assert_state(|panel| assert_eq!(panel.repair_prompt(), Some(RepairPrompt::Restore)))
        .step(
            run(Action::Repair),
            [Effect::Run {
                generation: 1,
                action: Action::Repair,
                scope: scope(),
            }],
        )
        .step(
            Intent::Finished {
                generation: 1,
                outcome: Ok(ActionOutcome::RepairFinished { cleared: false }),
            },
            [load(2)],
        )
        .step(loaded(2, snapshot(Some(RestoreState::Failed), false)), [])
        .assert_state(|panel| assert_eq!(panel.repair_prompt(), Some(RepairPrompt::Retry)))
        .step(Intent::Refresh, [load(3)])
        .step(loaded(3, restored), [])
        .assert_state(|panel| {
            assert_eq!(panel.repair_prompt(), None);
            assert_eq!(panel.snapshot().recovery, Some(Recovery::Restored));
        });
}

#[test]
fn terminal_pending_install_refreshes_and_a_stale_result_cannot_change_scope() {
    let action = Action::Install(vec!["vcrun2022".into()]);
    let done = InstallCompletion {
        job_id: "job-1".into(),
        profile_name: scope().profile_name,
        prefix_path: scope().prefix_path,
        install_succeeded: false,
        restore_state: RestoreState::Pending,
        restore_error: None,
    };
    let _ = Script::new(PrefixDeps::default())
        .step(Intent::Scope(scope()), [load(1)])
        .step(loaded(1, snapshot(None, false)), [])
        .step(
            run(action.clone()),
            [Effect::Run {
                generation: 1,
                action,
                scope: scope(),
            }],
        )
        .step(Intent::Refresh, [load(2)])
        .step(
            Intent::Finished {
                generation: 1,
                outcome: Ok(ActionOutcome::Installed(done.clone())),
            },
            [],
        )
        .step(loaded(2, snapshot(None, false)), [load(3)])
        .step(loaded(3, snapshot(Some(RestoreState::Pending), false)), [])
        .assert_state(|panel| {
            assert_eq!(panel.completion(), Some(&done));
            assert_eq!(panel.repair_prompt(), Some(RepairPrompt::Restore));
        })
        .step(Intent::Scope(GateScope::default()), [])
        .step(loaded(3, snapshot(None, false)), [])
        .assert_state(|panel| assert!(!panel.snapshot().loaded));
}

#[test]
fn offline_and_unverified_journals_block_install_but_not_check() {
    let mut unavailable = snapshot(None, false);
    unavailable.repair = None;
    let mut offline = snapshot(None, false);
    offline.offline = true;
    let install = Action::Install(vec!["vcrun2022".into()]);
    let _ = Script::new(PrefixDeps::default())
        .step(Intent::Scope(scope()), [load(1)])
        .step(loaded(1, unavailable), [])
        .step(run(install.clone()), [])
        .step(Intent::Refresh, [load(2)])
        .step(loaded(2, offline), [])
        .step(run(install), [])
        .assert_state(|panel| assert!(panel.allows(&Action::Check)));
}

#[test]
fn a_live_check_survives_readable_stale_cache_until_a_newer_observation() {
    let mut stale = snapshot(None, false);
    stale.packages = vec![package(DependencyState::Installed, 1)];
    let mut empty = snapshot(None, false);
    empty.packages.clear();
    let mut newer = snapshot(None, false);
    newer.packages = vec![package(DependencyState::Installed, 3)];
    let install = Action::Install(vec!["vcrun2022".into()]);
    let _ = Script::new(PrefixDeps::default())
        .step(Intent::Scope(scope()), [load(1)])
        .step(loaded(1, stale.clone()), [])
        .step(
            run(Action::Check),
            [Effect::Run {
                generation: 1,
                action: Action::Check,
                scope: scope(),
            }],
        )
        .step(
            Intent::Finished {
                generation: 1,
                outcome: Ok(ActionOutcome::Checked(vec![package(
                    DependencyState::Missing,
                    2,
                )])),
            },
            [load(2)],
        )
        .step(loaded(2, stale), [])
        .assert_state(|panel| assert!(panel.allows(&install)))
        .step(Intent::Refresh, [load(3)])
        .step(loaded(3, empty), [])
        .assert_state(|panel| assert!(panel.allows(&install)))
        .step(Intent::Refresh, [load(4)])
        .step(loaded(4, newer), [])
        .assert_state(|panel| {
            assert_eq!(
                panel.packages().next(),
                Some(("vcrun2022", DependencyState::Installed))
            );
            assert!(!panel.allows(&install));
        });
}

// YAN-2831: a failed check (e.g. no Proton build for winetricks) shows its
// error, and the refresh that follows the check does not clear it.
#[test]
fn a_failed_check_keeps_its_error_through_the_refresh() {
    const ERROR: &str = "winetricks must run with this profile's Proton build";
    let clean = snapshot(None, false);
    let _ = Script::new(PrefixDeps::default())
        .step(Intent::Scope(scope()), [load(1)])
        .step(loaded(1, clean.clone()), [])
        .step(
            run(Action::Check),
            [Effect::Run {
                generation: 1,
                action: Action::Check,
                scope: scope(),
            }],
        )
        .step(
            Intent::Finished {
                generation: 1,
                outcome: Err(ERROR.into()),
            },
            [load(2)],
        )
        .step(loaded(2, clean), [])
        .assert_state(|panel| {
            assert_eq!(panel.error(), Some(ERROR));
            assert!(panel.allows(&Action::Check), "the check can be retried");
        });
}

// YAN-2845: the panel names the tool that runs, not raw detection.
#[test]
fn the_tool_caption_names_the_tool_that_runs() {
    let mut snapshot = snapshot(None, false);
    assert_eq!(
        snapshot.tool_caption().as_deref(),
        Some("Dependency tool · Winetricks")
    );
    snapshot.tool = None;
    assert_eq!(snapshot.tool_caption(), None);
}

// YAN-2844: a loaded snapshot keeps the fallback notice for the panel.
#[test]
fn a_loaded_snapshot_carries_the_tool_notice() {
    let notice = "protontricks is set in Settings, but winetricks runs.";
    let mut with_notice = snapshot(None, false);
    with_notice.tool_notice = Some(notice.into());
    let _ = Script::new(PrefixDeps::default())
        .step(Intent::Scope(scope()), [load(1)])
        .step(loaded(1, with_notice), [])
        .assert_state(|panel| {
            assert_eq!(panel.snapshot().tool_notice.as_deref(), Some(notice));
        });
}
