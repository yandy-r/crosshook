//! The dependency gate: reducing its intents, running its effects through the gate port,
//! the install's streamed output, and opening and closing the gate modal.

use crosshook_view_model::launch::{GateEffect, GateIntent, GateState, LaunchAction, LaunchIntent};
use crosshook_view_model::{ServiceError, ServiceErrorKind, ViewModel as _};
use crosshook_widgets::overlay::ToastSpec;
use crosshook_widgets::r#virtual::{LogChunk, LogViewState};
use gpui::Context;

use super::LaunchFlow;
use crate::bridge::{call, stream, InstallFeed, InstallUpdate, LogUpdate};

impl LaunchFlow {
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
                        flow.install_started(feed, cx);
                        flow.gate_intent(
                            GateIntent::InstallRequestFinished { op, result: Ok(()) },
                            cx,
                        );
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
        let task = stream(cx, feed, move |flow: &mut Self, update, cx| match update {
            InstallUpdate::Log(update) => {
                log.push(match update {
                    LogUpdate::Lines(lines) => LogChunk::Lines(lines),
                    LogUpdate::Dropped(n) => LogChunk::Dropped { n },
                    LogUpdate::Truncated(bytes) => LogChunk::Truncated { bytes },
                });
                cx.notify();
            }
            InstallUpdate::Completed(completion) => {
                flow.install_task = None;
                flow.gate_intent(GateIntent::InstallCompleted(completion), cx);
            }
        });
        self.install_task = Some(task);
    }

    fn install_failed_to_start(&mut self, error: &ServiceError, cx: &mut Context<Self>) {
        let mut spec = ToastSpec::error("Dependencies could not be installed");
        spec.body = Some(install_error_text(error).to_owned());
        self.overlays.toast(spec, cx);
    }

    fn sync_gate_modal(&mut self, cx: &mut Context<Self>) {
        let wanted = !matches!(
            self.gate.state(),
            GateState::Idle | GateState::Checking { .. }
        );
        match (wanted, self.gate_modal) {
            (true, None) => {
                let state = self.gate.state().clone();
                self.gate_modal = crate::screens::launch::gate_modal::open(
                    cx.entity(),
                    &state,
                    &self.overlays,
                    cx,
                );
            }
            (false, Some(id)) => {
                self.gate_modal = None;
                self.install_log = None;
                self.overlays.close(id, cx);
            }
            _ => {}
        }
    }

    /// The gate modal closed (Escape, B, a button): cancel a pending launch that is still
    /// waiting for an answer.
    pub(in crate::screens::launch) fn gate_modal_closed(&mut self, cx: &mut Context<Self>) {
        self.gate_modal = None;
        let open = !matches!(
            self.gate.state(),
            GateState::Idle | GateState::Checking { .. }
        );
        if open {
            self.gate_intent(GateIntent::Cancel, cx);
        }
    }
}

/// Path-free text for an install that did not start (the service's messages can name the
/// prefix).
pub fn install_error_text(error: &ServiceError) -> &'static str {
    match &error.kind {
        ServiceErrorKind::Conflict => {
            "Another job is using this prefix. Try again when it finishes."
        }
        ServiceErrorKind::Unavailable if error.message.contains("offline") => {
            "Offline mode is on, so dependencies cannot be downloaded."
        }
        ServiceErrorKind::Unavailable => {
            "No dependency install tool (winetricks or protontricks) is available."
        }
        _ => "The dependency install could not start.",
    }
}

/// Runs a status, dependency or repair effect through the gate port. `Launch` and
/// `InstallDependencies` are handled by the flow itself.
fn run(flow: &mut LaunchFlow, effect: GateEffect, cx: &mut Context<LaunchFlow>) {
    let port = flow.host.gate.clone();
    match effect {
        GateEffect::CheckRepairStatus {
            op, prefix_path, ..
        } => {
            call(
                cx,
                port.repair_status(prefix_path),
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
            op, prefix_path, ..
        } => {
            call(cx, port.repair(prefix_path), move |flow, result, cx| {
                flow.gate_intent(GateIntent::RepairFinished { op, result }, cx);
            })
            .detach();
        }
        GateEffect::Launch(_) | GateEffect::InstallDependencies { .. } => {
            debug_assert!(false, "handled by the flow");
        }
    }
}
