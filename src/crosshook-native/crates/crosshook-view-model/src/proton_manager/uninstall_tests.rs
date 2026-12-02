use super::*;
use crate::testing::Script;
use crate::{ServiceError, ServiceErrorKind, ViewModel};

use ProtonManagerEffect as E;
use ProtonManagerIntent as I;

const PATH: &str = "/steam/compatibilitytools.d/GE-Proton9-1";

fn installed() -> ProtonManagerViewModel {
    let mut vm = ProtonManagerViewModel::default();
    vm.reduce(I::InstallsLoaded(Ok(vec![InstalledTool {
        name: "GE-Proton9-1".into(),
        path: PATH.into(),
        display: String::new(),
        is_official: false,
    }])));
    vm
}

fn plan(ids: &[&str]) -> UninstallPlan {
    UninstallPlan {
        conflicting_app_ids: ids.iter().map(|id| (*id).to_owned()).collect(),
    }
}

fn planned() -> Script<ProtonManagerViewModel> {
    Script::new(installed())
        .step(
            I::Uninstall(PATH.into()),
            [E::PlanUninstall { path: PATH.into() }],
        )
        // One flow at a time: a second request waits.
        .step(I::Uninstall(PATH.into()), [])
        .step(
            I::UninstallPlanned {
                path: PATH.into(),
                result: Ok(plan(&["620"])),
            },
            [],
        )
}

#[test]
fn uninstall_always_plans_then_waits_for_an_explicit_confirm() {
    planned()
        .assert_state(|vm| {
            let pending = vm.pending_uninstall().unwrap();
            assert_eq!(pending.stage, UninstallStage::Confirming(plan(&["620"])));
            assert_eq!(pending.seq, 1);
        })
        .step(
            I::UninstallAnswered {
                path: PATH.into(),
                confirmed: true,
            },
            [E::Uninstall { path: PATH.into() }],
        )
        // A repeated answer cannot send a second removal.
        .step(
            I::UninstallAnswered {
                path: PATH.into(),
                confirmed: true,
            },
            [],
        )
        .step(
            I::Uninstalled {
                path: PATH.into(),
                result: Ok(()),
            },
            [E::LoadInstalls],
        )
        .assert_state(|vm| {
            assert!(vm.pending_uninstall().is_none());
            assert_eq!(
                vm.banners(),
                [Banner::Uninstalled {
                    name: "GE-Proton9-1".into(),
                    conflicting: vec!["620".into()],
                }]
            );
        })
        .into_inner();
}

#[test]
fn an_empty_plan_still_needs_the_confirm() {
    Script::new(installed())
        .step(
            I::Uninstall(PATH.into()),
            [E::PlanUninstall { path: PATH.into() }],
        )
        .step(
            I::UninstallPlanned {
                path: PATH.into(),
                result: Ok(plan(&[])),
            },
            [],
        )
        .assert_state(|vm| {
            assert!(matches!(
                vm.pending_uninstall().unwrap().stage,
                UninstallStage::Confirming(_)
            ));
        })
        .into_inner();
}

#[test]
fn cancelling_the_confirm_removes_nothing() {
    planned()
        .step(
            I::UninstallAnswered {
                path: PATH.into(),
                confirmed: false,
            },
            [],
        )
        .assert_state(|vm| assert!(vm.pending_uninstall().is_none() && vm.banners().is_empty()))
        // A late confirm for a closed dialog does nothing.
        .step(
            I::UninstallAnswered {
                path: PATH.into(),
                confirmed: true,
            },
            [],
        )
        .into_inner();
}

#[test]
fn a_refused_plan_or_removal_shows_the_service_text() {
    let refused = ServiceError::new(
        ServiceErrorKind::Validation { field: "tool_path" },
        "Proton tool is outside the allowed install roots",
    );
    Script::new(installed())
        .step(
            I::Uninstall(PATH.into()),
            [E::PlanUninstall { path: PATH.into() }],
        )
        .step(
            I::UninstallPlanned {
                path: PATH.into(),
                result: Err(refused.clone()),
            },
            [],
        )
        .assert_state(|vm| {
            assert!(vm.pending_uninstall().is_none());
            assert_eq!(
                vm.banners(),
                [Banner::UninstallFailed(refused.message.clone())]
            );
        })
        .into_inner();
    planned()
        .step(
            I::UninstallAnswered {
                path: PATH.into(),
                confirmed: true,
            },
            [E::Uninstall { path: PATH.into() }],
        )
        .step(
            I::Uninstalled {
                path: PATH.into(),
                result: Err(ServiceError::new(ServiceErrorKind::Io, "uninstall failed")),
            },
            [],
        )
        .assert_state(|vm| {
            assert_eq!(
                vm.banners(),
                [Banner::UninstallFailed("uninstall failed".into())]
            );
        })
        .into_inner();
}

#[test]
fn only_listed_tools_can_be_uninstalled() {
    Script::new(installed())
        .step(I::Uninstall("/etc".into()), [])
        .step(
            I::UninstallPlanned {
                path: PATH.into(),
                result: Ok(plan(&[])),
            },
            [],
        )
        .assert_state(|vm| assert!(vm.pending_uninstall().is_none()))
        .into_inner();
}
