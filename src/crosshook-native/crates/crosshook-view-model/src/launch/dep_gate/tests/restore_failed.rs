//! YAN-2856: after a failed or pending install restore the gate reads the
//! repair status from the backend, so the repair modal names the Proton build
//! the repair would use; statuses the gate makes up keep the last loaded one.

use super::*;

fn requesting_build() -> RepairProton {
    RepairProton {
        source: RepairProtonSource::RequestingProfile,
        build_name: Some("GE-Proton11-16".into()),
        sets_up_prefix: true,
    }
}

fn with_build(status: RepairStatus) -> RepairStatus {
    RepairStatus {
        repair_proton: Some(requesting_build()),
        ..status
    }
}

fn repair_finished(op: u64, result: Result<RepairStatus, ServiceError>) -> GateIntent {
    GateIntent::RepairFinished {
        op: super::op(op),
        result,
    }
}

#[test]
fn a_failed_restore_shows_the_build_the_backend_names() {
    let backend = with_build(needs_repair(
        RestoreState::Failed,
        Some("restore timed out"),
    ));
    auto_installing(LaunchAction::Game)
        .step(
            completed(true, RestoreState::Failed, Some("restore timed out")),
            [check_repair(1)],
        )
        .assert_state(|vm| {
            assert!(
                matches!(
                    vm.state(),
                    GateState::Installing {
                        verifying: true,
                        ..
                    }
                ),
                "the modal stays busy until the status is read"
            );
        })
        .step(status_loaded(1, Ok(backend.clone())), [])
        .assert_state(|vm| {
            assert_eq!(vm.repair_status(), Some(&backend));
            assert_eq!(
                vm.repair_status().and_then(|s| s.repair_proton.as_ref()),
                Some(&requesting_build())
            );
            assert_eq!(vm.pending_action(), Some(LaunchAction::Game));
        })
        .into_inner();
}

#[test]
fn a_pending_restore_on_a_held_prefix_shows_busy_then_the_build() {
    let busy = RepairStatus {
        in_progress: true,
        ..needs_repair(RestoreState::Pending, None)
    };
    let backend = with_build(needs_repair(RestoreState::Pending, None));
    auto_installing(LaunchAction::Trainer)
        .step(
            completed(false, RestoreState::Pending, None),
            [check_repair(1)],
        )
        .step(status_loaded(1, Ok(busy)), [])
        .assert_state(|vm| assert!(matches!(vm.state(), GateState::Busy { .. })))
        .step(GateIntent::Retry, [check_repair(2)])
        .step(status_loaded(2, Ok(backend.clone())), [])
        .assert_state(|vm| assert_eq!(vm.repair_status(), Some(&backend)))
        .into_inner();
}

// The completion is authoritative that the prefix needs a repair: a status
// without a row never launches.
#[test]
fn a_status_without_a_row_keeps_the_completion_block() {
    auto_installing(LaunchAction::Game)
        .step(
            completed(true, RestoreState::Failed, Some("restore timed out")),
            [check_repair(1)],
        )
        .step(status_loaded(1, Ok(clean())), [])
        .assert_state(|vm| {
            assert_eq!(
                vm.repair_status(),
                Some(&needs_repair(
                    RestoreState::Failed,
                    Some("restore timed out")
                ))
            );
            assert_eq!(vm.pending_action(), Some(LaunchAction::Game));
        })
        .into_inner();
}

#[test]
fn a_late_status_of_an_older_gate_is_ignored() {
    auto_installing(LaunchAction::Game)
        .step(
            completed(true, RestoreState::Failed, None),
            [check_repair(1)],
        )
        .step(status_loaded(7, Ok(with_build(clean()))), [])
        .assert_state(|vm| {
            assert!(matches!(
                vm.state(),
                GateState::Installing {
                    verifying: true,
                    ..
                }
            ));
        })
        .into_inner();
}

/// Launch blocked on a backend repair status that names the build (op 1).
fn blocked_with_build() -> Script<DepGate> {
    gate(&[], false)
        .step(
            GateIntent::RequestLaunch(LaunchAction::Game),
            [check_repair(1)],
        )
        .step(
            status_loaded(1, Ok(with_build(needs_repair(RestoreState::Failed, None)))),
            [],
        )
        .step(GateIntent::Repair, [repair(2)])
}

#[test]
fn a_failed_repair_call_keeps_the_last_loaded_build() {
    blocked_with_build()
        .step(repair_finished(2, Err(error("repair crashed"))), [])
        .assert_state(|vm| {
            let status = vm.repair_status().expect("still blocked");
            assert_eq!(status.last_error.as_deref(), Some("repair crashed"));
            assert_eq!(status.repair_proton, Some(requesting_build()));
        })
        .into_inner();
}

#[test]
fn a_failed_verification_keeps_the_last_loaded_build() {
    blocked_with_build()
        .step(repair_finished(2, Ok(clean())), [check_repair(2)])
        .step(status_loaded(2, Err(error("journal unavailable"))), [])
        .assert_state(|vm| {
            let status = vm.repair_status().expect("still blocked");
            assert_eq!(status.repair_proton, Some(requesting_build()));
        })
        .into_inner();
}

// A held prefix shows Busy; a retry whose read fails or finds no row still
// blocks with the completion's status and never launches.
#[test]
fn a_retry_after_busy_keeps_the_completion_block() {
    let busy = RepairStatus {
        in_progress: true,
        ..needs_repair(RestoreState::Pending, None)
    };
    for retry in [Ok(clean()), Err(error("journal unavailable"))] {
        auto_installing(LaunchAction::Game)
            .step(
                completed(true, RestoreState::Failed, Some("restore timed out")),
                [check_repair(1)],
            )
            .step(status_loaded(1, Ok(busy.clone())), [])
            .step(GateIntent::Retry, [check_repair(2)])
            .step(status_loaded(2, retry), [])
            .assert_state(|vm| {
                assert_eq!(
                    vm.repair_status(),
                    Some(&needs_repair(
                        RestoreState::Failed,
                        Some("restore timed out")
                    ))
                );
            })
            .into_inner();
    }
}
