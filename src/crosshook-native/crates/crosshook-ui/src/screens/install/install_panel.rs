//! The Install tab's gpui state and effect plumbing: text inputs, the runner
//! and Proton selects, the debounced default prefix, the confirmation, the
//! start and the installer's event stream. The review the success opens
//! lives in [`super::review_modal`].

use std::collections::HashMap;

use crosshook_view_model::install::launch_draft::InstallLaunchModel;
use crosshook_view_model::install::InstallStep;
use crosshook_view_model::install::{
    InstallEffect, InstallField, InstallGameModel, InstallIntent, InstallStart,
};
use crosshook_view_model::profile::editor::ProtonInstalls;
use crosshook_widgets::form::{KeyValueTableState, SelectState, TextInputState};
use crosshook_widgets::overlay::{ConfirmSpec, ToastSpec};
use crosshook_widgets::r#virtual::{LogChunk, LogViewState};
use gpui::{AppContext as _, Context, Entity, Task, Window};

use super::review_modal::ReviewSlot;
use super::{InstallScreen, PREFIX_DELAY};
use crate::bridge::{
    call, stream, GeneratedProfile, InstallerFeed, InstallerUpdate, Keyed, LogUpdate,
};

/// The fields with a text input (every field but the runner method, which is
/// a select).
pub(super) const TEXT_FIELDS: [InstallField; 13] = [
    InstallField::ProfileName,
    InstallField::DisplayName,
    InstallField::InstallerPath,
    InstallField::TrainerPath,
    InstallField::ProtonPath,
    InstallField::PrefixPath,
    InstallField::InstalledGameExecutablePath,
    InstallField::LauncherIconPath,
    InstallField::CustomCoverArtPath,
    InstallField::SteamAppId,
    InstallField::CustomPortraitArtPath,
    InstallField::CustomBackgroundArtPath,
    InstallField::WorkingDirectory,
];

/// The Install tab's state.
pub(super) struct InstallPanel {
    pub model: InstallGameModel,
    pub texts: HashMap<InstallField, Entity<TextInputState>>,
    pub runner_select: Entity<SelectState>,
    pub proton_select: Entity<SelectState>,
    pub proton: ProtonInstalls,
    pub proton_request: Option<u64>,
    pub log: LogViewState,
    pub runs: Keyed<String, Task<()>>,
    /// The default-prefix debounce in flight (dropped and replaced on every
    /// new request).
    pub prefix_task: Option<Task<()>>,
    /// The generated profile of the last successful install (opaque), kept
    /// for the review until the next start or a reset.
    pub generated: Option<GeneratedProfile>,
    pub review: ReviewSlot,
    /// The launch preset and custom environment variables the review saves.
    pub launch: InstallLaunchModel,
    pub preset_select: Entity<SelectState>,
    pub env_table: Entity<KeyValueTableState>,
    /// The selected step sub-tab (runtime-only, kept across Reset as in
    /// Classic).
    pub step: InstallStep,
}

impl InstallPanel {
    pub fn new(window: &mut Window, cx: &mut Context<InstallScreen>) -> Self {
        let texts = TEXT_FIELDS
            .into_iter()
            .map(|field| (field, cx.new(|cx| TextInputState::new(window, cx))))
            .collect();
        Self {
            model: InstallGameModel::new(),
            texts,
            runner_select: cx.new(|_| SelectState::new()),
            proton_select: cx.new(|_| SelectState::new()),
            proton: ProtonInstalls::Idle,
            proton_request: None,
            log: LogViewState::default(),
            runs: Keyed::default(),
            prefix_task: None,
            generated: None,
            review: ReviewSlot::new(window, cx),
            launch: InstallLaunchModel::new(),
            preset_select: cx.new(|_| SelectState::new()),
            env_table: cx.new(|cx| KeyValueTableState::new(window, cx)),
            step: InstallStep::default(),
        }
    }
}

impl InstallScreen {
    pub(super) fn install_effect(&mut self, effect: InstallEffect, cx: &mut Context<Self>) {
        match effect {
            InstallEffect::ResolveDefaultPrefix {
                request,
                profile_name,
            } => {
                // The screen debounces: only the latest request fires, and
                // the model drops every superseded answer.
                let port = self.host.install.clone();
                let delay = cx.background_executor().timer(PREFIX_DELAY);
                let work = async move {
                    delay.await;
                    port.resolve_default_prefix(profile_name).await
                };
                self.install.prefix_task = Some(call(cx, work, move |screen, result, cx| {
                    screen.install.prefix_task = None;
                    screen
                        .send_install(InstallIntent::DefaultPrefixResolved { request, result }, cx);
                }));
            }
            InstallEffect::PickPath { request, field } => {
                let Some(spec) = field.picker() else {
                    return;
                };
                let work = self.host.chooser.choose(spec);
                call(cx, work, move |screen, result, cx| {
                    screen.send_install(
                        InstallIntent::PathPicked {
                            request,
                            field,
                            result,
                        },
                        cx,
                    );
                })
                .detach();
            }
            InstallEffect::ConfirmStart => self.confirm_install(cx),
            InstallEffect::Validate {
                generation,
                request,
            } => {
                let work = self.host.install.validate(request);
                call(cx, work, move |screen, outcome, cx| {
                    screen.send_install(
                        InstallIntent::Validated {
                            generation,
                            outcome,
                        },
                        cx,
                    );
                })
                .detach();
            }
            InstallEffect::Start {
                generation,
                request,
            } => {
                let work = self.host.install.start(request);
                call(cx, work, move |screen, result, cx| match result {
                    Ok(started) => {
                        let InstallStartAck { run_id, feed } = started;
                        screen.send_install(
                            InstallIntent::StartFinished {
                                generation,
                                result: Ok(InstallStart {
                                    run_id: run_id.clone(),
                                }),
                            },
                            cx,
                        );
                        if screen.install.model.run_id() == Some(run_id.as_str()) {
                            screen.attach_install_run(run_id, feed, cx);
                        }
                    }
                    Err(error) => screen.send_install(
                        InstallIntent::StartFinished {
                            generation,
                            result: Err(error),
                        },
                        cx,
                    ),
                })
                .detach();
            }
            InstallEffect::CancelRun => {
                call(cx, self.host.install.cancel(), |_, _, _| {}).detach();
            }
            InstallEffect::OpenReview { source, payload } => {
                self.open_review(source, payload, cx);
            }
        }
    }

    /// Asks for confirmation before the start. A dirty review draft is
    /// discarded by a new install, so it asks first (Classic
    /// `onRequestInstallAction('retry')`).
    fn confirm_install(&mut self, cx: &mut Context<Self>) {
        self.confirm_install_with(false, cx);
    }

    fn confirm_install_with(&mut self, acknowledged: bool, cx: &mut Context<Self>) {
        if !acknowledged && self.install.review.is_dirty() {
            let spec = ConfirmSpec::destructive(
                "Start a new install?",
                "Starting another install will discard the current review draft before the new result arrives.",
                "Start retry",
            )
            .cancel_label("Keep current draft");
            let weak = cx.weak_entity();
            if self
                .overlays
                .confirm_then(spec, cx, move |confirmed, _, cx| {
                    if confirmed {
                        weak.update(cx, |screen, cx| screen.confirm_install_with(true, cx))
                            .ok();
                    }
                })
                .is_none()
            {
                self.overlays.toast(
                    ToastSpec::error("Close the open dialog before installing"),
                    cx,
                );
            }
            return;
        }
        // A clean retained review has nothing to lose: a new install
        // replaces it. A dirty one is discarded only after this final
        // confirmation, never merely by opening it.
        let spec = ConfirmSpec::new(
            &self.install.model.confirm_title(),
            &self.install.model.confirm_body(),
        )
        .confirm_label("Install");
        let weak = cx.weak_entity();
        let opened = self
            .overlays
            .confirm_then(spec, cx, move |confirmed, _, cx| {
                if confirmed {
                    weak.update(cx, |screen, cx| {
                        screen.discard_review(cx);
                        screen.send_install(InstallIntent::StartConfirmed, cx);
                    })
                    .ok();
                }
            });
        if opened.is_none() {
            self.overlays.toast(
                ToastSpec::error("Close the open dialog before installing"),
                cx,
            );
        }
    }

    /// Reset from the page: a dirty review draft asks first (Classic
    /// `onRequestInstallAction('reset')`).
    pub fn reset_install(&mut self, cx: &mut Context<Self>) {
        if self.install.review.is_dirty() {
            let spec = ConfirmSpec::destructive(
                "Reset the install session?",
                "Resetting the install form will discard the current review draft and clear the install session.",
                "Reset form",
            )
            .cancel_label("Keep current draft");
            let weak = cx.weak_entity();
            if self
                .overlays
                .confirm_then(spec, cx, move |confirmed, _, cx| {
                    if confirmed {
                        weak.update(cx, |screen, cx| {
                            screen.discard_review(cx);
                            screen.send_install(InstallIntent::Reset, cx);
                        })
                        .ok();
                    }
                })
                .is_none()
            {
                self.overlays.toast(
                    ToastSpec::error("Close the open dialog before resetting the install form"),
                    cx,
                );
            }
            return;
        }
        self.discard_review(cx);
        self.send_install(InstallIntent::Reset, cx);
    }

    fn attach_install_run(&mut self, run_id: String, feed: InstallerFeed, cx: &mut Context<Self>) {
        self.install.runs.ensure(run_id.clone(), || {
            stream(cx, feed, move |screen, update, cx| match update {
                InstallerUpdate::Log { run_id, update } => {
                    if screen.install.model.run_id() != Some(run_id.as_str()) {
                        return;
                    }
                    screen.install.log.push(log_chunk(update));
                    screen.send_install(InstallIntent::Output { run_id }, cx);
                }
                InstallerUpdate::Finished { run_id, completion } => {
                    screen.install.runs.remove(&run_id);
                    // The generated profile stays with the panel for the
                    // review; the model gets the rest of the result.
                    let completion = completion.map(|done| {
                        done.map(|installed| {
                            screen.install.generated = Some(installed.profile);
                            installed.result
                        })
                    });
                    screen.send_install(InstallIntent::Finished { run_id, completion }, cx);
                }
            })
        });
    }
}

/// The production port's acknowledgement, as the screen destructures it.
type InstallStartAck = crate::bridge::StartedInstaller;

fn log_chunk(update: LogUpdate) -> LogChunk {
    match update {
        LogUpdate::Lines(lines) => LogChunk::Lines(lines),
        LogUpdate::Dropped(n) => LogChunk::Dropped { n },
        LogUpdate::Truncated(bytes) => LogChunk::Truncated { bytes },
    }
}
