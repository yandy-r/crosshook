//! Profile prefix dependency panel and effect delivery.

mod panel;
mod repair;

use std::rc::Rc;

use crosshook_view_model::launch::{GateScope, RepairStatus};
use crosshook_view_model::prefix_deps::{Action, ActionOutcome, Effect, Intent, PrefixDeps};
use crosshook_view_model::ViewModel as _;
use crosshook_widgets::overlay::{ConfirmSpec, Overlays};
use crosshook_widgets::r#virtual::{LogChunk, LogViewState};
use gpui::{Context, Task};

use crate::bridge::{
    call, install_refusal, job_subscription, stream, InstallFeed, InstallUpdate, LogUpdate,
    PrefixDepsPort,
};
use crate::platform::clipboard::Clipboard;
use crate::screens::launch::flow::{install_error_text, MSG_PROTON_BUILD_REQUIRED};

/// The dependency panel embedded in Hero Detail.
pub struct PrefixDepsPanel {
    model: PrefixDeps,
    port: Rc<dyn PrefixDepsPort>,
    overlays: Overlays,
    clipboard: Rc<dyn Clipboard>,
    activity: Option<Task<()>>,
    install: Option<Task<()>>,
    log: Option<LogViewState>,
    show_full_log: bool,
}

impl PrefixDepsPanel {
    pub(crate) fn new(
        port: Rc<dyn PrefixDepsPort>,
        overlays: Overlays,
        clipboard: Rc<dyn Clipboard>,
    ) -> Self {
        Self {
            model: PrefixDeps::default(),
            port,
            overlays,
            clipboard,
            activity: None,
            install: None,
            log: None,
            show_full_log: false,
        }
    }

    pub(crate) fn set_scope(&mut self, scope: GateScope, cx: &mut Context<Self>) {
        let old = self.model.generation();
        let prefix = scope.prefix_path.clone();
        self.send(Intent::Scope(scope), cx);
        let generation = self.model.generation();
        if old == generation {
            return;
        }
        self.activity = None;
        self.install = None;
        self.log = None;
        self.show_full_log = false;
        if !prefix.is_empty() {
            self.watch_activity(prefix, generation, cx);
        }
    }

    fn watch_activity(&mut self, prefix: String, generation: u64, cx: &mut Context<Self>) {
        self.activity = Some(call(
            cx,
            self.port.activity(prefix),
            move |panel, result, cx| {
                if panel.model.generation() != generation {
                    return;
                }
                if let Ok(feed) = result {
                    panel.activity = Some(stream(cx, feed, |panel: &mut Self, (), cx| {
                        panel.send(Intent::Refresh, cx);
                    }));
                    // Close the race between the first snapshot and attaching to the lock feed.
                    panel.send(Intent::Refresh, cx);
                } else {
                    panel.activity = None;
                }
            },
        ));
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let prefix = self.model.scope().prefix_path.clone();
        if self.activity.is_none() && !prefix.is_empty() {
            self.watch_activity(prefix, self.model.generation(), cx);
        }
        self.send(Intent::Refresh, cx);
    }

    fn act(&mut self, action: Action, cx: &mut Context<Self>) {
        if !self.model.allows(&action) {
            return;
        }
        let generation = self.model.generation();
        let confirmation = match &action {
            Action::Check => {
                self.send(Intent::Run { generation, action }, cx);
                return;
            }
            Action::Install(packages) => install_confirm(packages, "Install"),
            Action::Repair => repair_confirm("Restore", self.model.snapshot().repair.as_ref()),
        };
        let answer = self.overlays.confirm(confirmation, cx);
        call(cx, answer, move |panel, accepted, cx| {
            if accepted {
                panel.send(Intent::Run { generation, action }, cx);
            }
        })
        .detach();
    }

    fn send(&mut self, intent: Intent, cx: &mut Context<Self>) {
        for effect in self.model.reduce(intent) {
            self.run(effect, cx);
        }
        cx.notify();
    }

    fn finish(
        &mut self,
        generation: u64,
        outcome: Result<ActionOutcome, String>,
        cx: &mut Context<Self>,
    ) {
        self.send(
            Intent::Finished {
                generation,
                outcome,
            },
            cx,
        );
    }

    fn run(&mut self, effect: Effect, cx: &mut Context<Self>) {
        match effect {
            Effect::Load {
                generation,
                read_id,
                scope,
            } => {
                call(cx, self.port.snapshot(scope), move |panel, snapshot, cx| {
                    panel.send(
                        Intent::Loaded {
                            generation,
                            read_id,
                            snapshot,
                        },
                        cx,
                    );
                })
                .detach();
            }
            Effect::Run {
                generation,
                action,
                scope,
            } => match action {
                Action::Check => {
                    call(cx, self.port.check(scope), move |panel, result, cx| {
                        let outcome = result.map(ActionOutcome::Checked).map_err(|error| {
                            if error.kind == (crosshook_view_model::ServiceErrorKind::Validation { field: "steam_app_id" }) {
                                "Protontricks needs a valid Steam App ID for this profile. You can also install Winetricks on the host."
                            } else if error.kind == (crosshook_view_model::ServiceErrorKind::Validation { field: "proton_path" }) {
                                MSG_PROTON_BUILD_REQUIRED
                            } else {
                                "The dependency check failed. Verify the prefix and host tool, then try again."
                            }.to_owned()
                        });
                        panel.finish(generation, outcome, cx);
                    }).detach();
                }
                Action::Install(packages) => {
                    self.log = Some(LogViewState::default());
                    self.show_full_log = false;
                    let work =
                        self.port
                            .start_install(scope.profile_name, scope.prefix_path, packages);
                    call(cx, work, move |panel, result, cx| {
                        if panel.model.generation() != generation {
                            return;
                        }
                        match result {
                            Ok(feed) => panel.follow_install(generation, feed, cx),
                            Err(error) => {
                                panel.log = None;
                                panel.finish(
                                    generation,
                                    Err(install_error_text(install_refusal(&error)).to_owned()),
                                    cx,
                                );
                            }
                        }
                    })
                    .detach();
                }
                Action::Repair => {
                    call(cx, self.port.repair(scope.profile_name, scope.prefix_path), move |panel, result, cx| {
                        let outcome = result.map(|status| ActionOutcome::RepairFinished { cleared: !status.required }).map_err(|error| {
                            if error.kind == crosshook_view_model::ServiceErrorKind::Conflict {
                                "Another job is using this prefix. Try again when it finishes."
                            } else {
                                "CrossHook could not verify the Windows-version repair."
                            }.to_owned()
                        });
                        panel.finish(generation, outcome, cx);
                    }).detach();
                }
            },
        }
    }

    fn follow_install(&mut self, generation: u64, feed: InstallFeed, cx: &mut Context<Self>) {
        self.install = Some(job_subscription(
            cx,
            feed,
            move |panel: &mut Self, update, cx| match update {
                InstallUpdate::Log(update) => {
                    if let Some(log) = &panel.log {
                        log.push(log_chunk(update));
                        cx.notify();
                    }
                }
                InstallUpdate::Completed(completion) => {
                    panel.finish(generation, Ok(ActionOutcome::Installed(completion)), cx);
                    panel.install = None;
                }
            },
        ));
    }
}

pub(crate) fn log_chunk(update: LogUpdate) -> LogChunk {
    match update {
        LogUpdate::Lines(lines) => LogChunk::Lines(lines),
        LogUpdate::Dropped(n) => LogChunk::Dropped { n },
        LogUpdate::Truncated(bytes) => LogChunk::Truncated { bytes },
    }
}

pub(crate) fn install_confirm(packages: &[String], label: &str) -> ConfirmSpec {
    ConfirmSpec::new(
        "Install Prefix Dependencies",
        "Downloads require internet access and may take several minutes. Quitting during installation can delay exit by up to 9 seconds and leave Windows-version recovery pending.",
    )
    .details(&format!("Packages to install: {}", packages.join(", ")))
    .confirm_label(label)
}

/// Confirmation of a Windows-version repair; `status` adds the text naming
/// the Proton build the repair runs with (YAN-2843).
pub(crate) fn repair_confirm(label: &str, status: Option<&RepairStatus>) -> ConfirmSpec {
    let spec = ConfirmSpec::destructive(
        "Restore the prefix’s Windows version?",
        "CrossHook will restore and verify the Windows compatibility version stored for this prefix. Close any game or trainer using the prefix first.",
        label,
    );
    match status.and_then(|status| status.repair_proton.as_ref()) {
        Some(proton) => spec.details(&proton.notice()),
        None => spec,
    }
}

#[cfg(test)]
mod tests;
