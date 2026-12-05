//! The dependency gate: reducing its intents, running its effects through the gate port,
//! the install's streamed output, and opening and closing the gate modal.

use crosshook_view_model::launch::{GateEffect, GateIntent, GateState, LaunchAction, LaunchIntent};
use crosshook_view_model::{ServiceError, ViewModel as _};
use crosshook_widgets::overlay::{ModalId, ToastSpec};
use crosshook_widgets::r#virtual::LogViewState;
use gpui::Context;

use super::LaunchFlow;
use crate::bridge::{
    call, install_refusal, job_subscription, InstallFeed, InstallRefusal, InstallUpdate,
};

use crate::screens::prefix_deps::{install_confirm, log_chunk, repair_confirm};

impl LaunchFlow {
    pub(in crate::screens::launch) fn confirm_gate(
        &mut self,
        intent: GateIntent,
        cx: &mut Context<Self>,
    ) {
        let state = self.gate.state().clone();
        let spec = match (&intent, &state) {
            (GateIntent::InstallDependencies, GateState::Missing { packages, .. }) => {
                install_confirm(packages, "Install + Launch")
            }
            (
                GateIntent::Repair,
                GateState::RepairRequired {
                    status,
                    repairing: false,
                    ..
                },
            ) => repair_confirm("Restore + Launch", Some(status)),
            _ => return,
        };
        let generation = self.target_generation;
        let answer = self.overlays.confirm(spec, cx);
        call(cx, answer, move |flow, accepted, cx| {
            if accepted && flow.target_generation == generation && flow.gate.state() == &state {
                flow.gate_intent(intent, cx);
            }
        })
        .detach();
    }

    pub fn gate_intent(&mut self, intent: GateIntent, cx: &mut Context<Self>) {
        let effects = self.gate.reduce(intent);
        for effect in effects {
            self.run_gate_effect(effect, cx);
        }
        self.sync_gate_modal(cx);
        cx.notify();
    }

    fn run_gate_effect(&mut self, effect: GateEffect, cx: &mut Context<Self>) {
        match effect {
            GateEffect::Launch(action) => {
                let intent = match action {
                    LaunchAction::Game => LaunchIntent::LaunchGame,
                    LaunchAction::Trainer => LaunchIntent::LaunchTrainer,
                };
                self.panel_intent(intent, cx);
            }
            GateEffect::InstallDependencies {
                op,
                profile_name,
                prefix_path,
                packages,
            } => {
                let work = self
                    .host
                    .gate
                    .start_install(profile_name, prefix_path, packages);
                call(cx, work, move |flow, result, cx| match result {
                    Ok(feed) => {
                        flow.gate_intent(
                            GateIntent::InstallRequestFinished {
                                op,
                                result: Ok(feed.job_id().to_owned()),
                            },
                            cx,
                        );
                        if matches!(
                            flow.gate.state(),
                            GateState::Installing { job_id: Some(job_id), .. }
                                if job_id == feed.job_id()
                        ) {
                            flow.install_started(feed, cx);
                        }
                    }
                    Err(error) => {
                        flow.install_failed_to_start(&error, cx);
                        flow.gate_intent(
                            GateIntent::InstallRequestFinished {
                                op,
                                result: Err(error),
                            },
                            cx,
                        );
                    }
                })
                .detach();
            }
            other => run(self, other, cx),
        }
    }

    fn install_started(&mut self, feed: InstallFeed, cx: &mut Context<Self>) {
        let log = LogViewState::default();
        self.install_log = Some(log.clone());
        let job_id = feed.job_id().to_owned();
        let task = job_subscription(cx, feed, move |flow: &mut Self, update, cx| match update {
            InstallUpdate::Log(update) => {
                log.push(log_chunk(update));
                cx.notify();
            }
            InstallUpdate::Completed(completion) if completion.job_id == job_id => {
                flow.install_task = None;
                flow.gate_intent(GateIntent::InstallCompleted(completion), cx);
            }
            InstallUpdate::Completed(_) => {}
        });
        self.install_task = Some(task);
    }

    fn install_failed_to_start(&mut self, error: &ServiceError, cx: &mut Context<Self>) {
        let mut spec = ToastSpec::error("Dependencies could not be installed");
        spec.body = Some(install_error_text(install_refusal(error)).to_owned());
        self.overlays.toast(spec, cx);
    }

    fn sync_gate_modal(&mut self, cx: &mut Context<Self>) {
        let wanted = !matches!(
            self.gate.state(),
            GateState::Idle | GateState::Checking { .. }
        );
        match (wanted, self.gate_modal) {
            (true, None) => {
                self.gate_modal =
                    crate::screens::launch::gate_modal::open(cx.entity(), &self.overlays, cx);
            }
            (false, Some(id)) => {
                self.gate_modal = None;
                self.overlays.close(id, cx);
            }
            _ => {}
        }
        if !wanted {
            self.install_log = None;
        }
    }

    /// Modal `id` closed (Escape, B, a button). A pending launch still waiting for an answer
    /// is cancelled; while an install or repair runs the gate cannot cancel, so the modal opens
    /// again (the launch must not fire unseen). A close of an older modal is ignored.
    pub(in crate::screens::launch) fn gate_modal_closed(
        &mut self,
        id: ModalId,
        cx: &mut Context<Self>,
    ) {
        if self.gate_modal != Some(id) {
            return;
        }
        self.gate_modal = None;
        let open = !matches!(
            self.gate.state(),
            GateState::Idle | GateState::Checking { .. }
        );
        if open {
            // Reduces Cancel, then re-syncs: a locked gate reopens its modal.
            self.gate_intent(GateIntent::Cancel, cx);
        }
    }
}

/// Path-free text for a check or install that winetricks cannot run because
/// the profile has no usable Proton build (`Validation { field: "proton_path" }`).
pub const MSG_PROTON_BUILD_REQUIRED: &str = "winetricks must run with this profile's Proton build, never the system Wine. Set this profile's Proton path to an installed Proton build, then try again.";

/// Path-free text for an install that did not start.
pub fn install_error_text(refusal: InstallRefusal) -> &'static str {
    match refusal {
        InstallRefusal::Busy => "Another job is using this prefix. Try again when it finishes.",
        InstallRefusal::RepairRequired => {
            "This prefix needs its Windows version repaired before dependencies can be installed."
        }
        InstallRefusal::Offline => "Offline mode is on, so dependencies cannot be downloaded.",
        InstallRefusal::NoTool => {
            "No dependency install tool (winetricks or protontricks) is available."
        }
        InstallRefusal::NoProtonBuild => MSG_PROTON_BUILD_REQUIRED,
        InstallRefusal::Other => "The dependency install could not start.",
    }
}

/// Runs a status, dependency or repair effect through the gate port. `Launch` and
/// `InstallDependencies` are handled by the flow itself.
fn run(flow: &mut LaunchFlow, effect: GateEffect, cx: &mut Context<LaunchFlow>) {
    let port = flow.host.gate.clone();
    match effect {
        GateEffect::CheckRepairStatus {
            op,
            profile_name,
            prefix_path,
        } => {
            call(
                cx,
                port.repair_status(profile_name, prefix_path),
                move |flow, result, cx| {
                    flow.gate_intent(GateIntent::RepairStatusLoaded { op, result }, cx);
                },
            )
            .detach();
        }
        GateEffect::CheckDependencies {
            op,
            profile_name,
            prefix_path,
        } => {
            let work = port.dependency_status(profile_name, prefix_path);
            call(cx, work, move |flow, result, cx| {
                flow.gate_intent(GateIntent::DependenciesLoaded { op, result }, cx);
            })
            .detach();
        }
        GateEffect::RepairPrefixVersion {
            op,
            profile_name,
            prefix_path,
        } => {
            let work = port.repair(profile_name, prefix_path);
            call(cx, work, move |flow, result, cx| {
                flow.gate_intent(GateIntent::RepairFinished { op, result }, cx);
            })
            .detach();
        }
        GateEffect::Launch(_) | GateEffect::InstallDependencies { .. } => {
            debug_assert!(false, "handled by the flow");
        }
    }
}
