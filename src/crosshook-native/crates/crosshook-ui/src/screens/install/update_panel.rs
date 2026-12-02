//! The Update tab's gpui state and effect plumbing: the target profile
//! select, the path fields, the confirmation, the start and the updater's
//! event stream. The tab mounts (lists the `proton_run` profiles) the first
//! time it is shown, and keeps its state across tab switches.

use std::collections::HashMap;

use crosshook_view_model::install::{UpdateEffect, UpdateField, UpdateGameModel, UpdateIntent};
use crosshook_view_model::profile::editor::ProtonInstalls;
use crosshook_widgets::form::{SelectState, TextInputState};
use crosshook_widgets::overlay::{ConfirmSpec, ToastSpec};
use crosshook_widgets::r#virtual::{LogChunk, LogViewState};
use gpui::{AppContext as _, Context, Entity, Task, Window};

use super::InstallScreen;
use crate::bridge::{call, stream, Keyed, LogUpdate, UpdaterFeed, UpdaterUpdate};

/// The tab's text inputs, in form order.
pub(super) const TEXT_FIELDS: [UpdateField; 3] = [
    UpdateField::UpdaterPath,
    UpdateField::ProtonPath,
    UpdateField::PrefixPath,
];

/// The Update tab's state.
pub(super) struct UpdatePanel {
    pub model: UpdateGameModel,
    pub texts: HashMap<UpdateField, Entity<TextInputState>>,
    /// The target profile select.
    pub profile_select: Entity<SelectState>,
    pub proton_select: Entity<SelectState>,
    pub proton: ProtonInstalls,
    pub proton_request: Option<u64>,
    pub log: LogViewState,
    pub runs: Keyed<String, Task<()>>,
    /// Whether the tab mounted (its profile list was asked for).
    pub mounted: bool,
}

impl UpdatePanel {
    /// The panel's inputs exist from the start; `mount` asks for its
    /// profiles the first time the tab shows.
    pub fn new(window: &mut Window, cx: &mut Context<InstallScreen>) -> Self {
        let texts = TEXT_FIELDS
            .into_iter()
            .map(|field| (field, cx.new(|cx| TextInputState::new(window, cx))))
            .collect();
        Self {
            model: UpdateGameModel::new(),
            texts,
            profile_select: cx.new(|_| SelectState::new()),
            proton_select: cx.new(|_| SelectState::new()),
            proton: ProtonInstalls::Idle,
            proton_request: None,
            log: LogViewState::default(),
            runs: Keyed::default(),
            mounted: false,
        }
    }
}

impl InstallScreen {
    pub(super) fn update_effect(&mut self, effect: UpdateEffect, cx: &mut Context<Self>) {
        match effect {
            UpdateEffect::LoadProfiles { request } => {
                let work = self.host.update.list_profiles();
                call(cx, work, move |screen, result, cx| {
                    screen.send_update(UpdateIntent::ProfilesLoaded { request, result }, cx);
                })
                .detach();
            }
            UpdateEffect::LoadProfile { request, name } => {
                let work = self.host.update.load_profile(name.clone());
                call(cx, work, move |screen, result, cx| {
                    screen.send_update(
                        UpdateIntent::ProfileLoaded {
                            request,
                            name,
                            result,
                        },
                        cx,
                    );
                })
                .detach();
            }
            UpdateEffect::PickPath { request, field } => {
                let Some(spec) = field.picker() else {
                    return;
                };
                let work = self.host.chooser.choose(spec);
                call(cx, work, move |screen, result, cx| {
                    screen.send_update(
                        UpdateIntent::PathPicked {
                            request,
                            field,
                            result,
                        },
                        cx,
                    );
                })
                .detach();
            }
            UpdateEffect::ConfirmStart => self.confirm_update(cx),
            UpdateEffect::Validate {
                generation,
                request,
            } => {
                let work = self.host.update.validate(request);
                call(cx, work, move |screen, outcome, cx| {
                    screen.send_update(
                        UpdateIntent::Validated {
                            generation,
                            outcome,
                        },
                        cx,
                    );
                })
                .detach();
            }
            UpdateEffect::Start {
                generation,
                request,
            } => {
                let work = self.host.update.start(request);
                call(cx, work, move |screen, result, cx| match result {
                    Ok(started) => {
                        let run_id = started.result.run_id.clone();
                        let crate::bridge::StartedUpdater { result, feed } = started;
                        screen.send_update(
                            UpdateIntent::StartFinished {
                                generation,
                                result: Ok(result),
                            },
                            cx,
                        );
                        if screen.update_model().run_id() == Some(run_id.as_str()) {
                            screen.attach_update_run(run_id, feed, cx);
                        }
                    }
                    Err(error) => screen.send_update(
                        UpdateIntent::StartFinished {
                            generation,
                            result: Err(error),
                        },
                        cx,
                    ),
                })
                .detach();
            }
            UpdateEffect::CancelRun => {
                call(cx, self.host.update.cancel(), |_, _, _| {}).detach();
            }
        }
    }

    /// Asks for confirmation before the update (Classic's dialog).
    fn confirm_update(&mut self, cx: &mut Context<Self>) {
        let (title, body) = {
            let model = self.update_model();
            (model.confirm_title(), model.confirm_body())
        };
        let spec = ConfirmSpec::new(&title, &body).confirm_label("Apply Update");
        let weak = cx.weak_entity();
        let opened = self
            .overlays
            .confirm_then(spec, cx, move |confirmed, _, cx| {
                if confirmed {
                    weak.update(cx, |screen, cx| {
                        screen.send_update(UpdateIntent::StartConfirmed, cx);
                    })
                    .ok();
                }
            });
        if opened.is_none() {
            self.overlays.toast(
                ToastSpec::error("Close the open dialog before applying the update"),
                cx,
            );
        }
    }

    fn attach_update_run(&mut self, run_id: String, feed: UpdaterFeed, cx: &mut Context<Self>) {
        self.update.runs.ensure(run_id.clone(), || {
            stream(cx, feed, move |screen, update, cx| match update {
                UpdaterUpdate::Log { run_id, update } => {
                    if screen.update_model().run_id() != Some(run_id.as_str()) {
                        return;
                    }
                    screen.update.log.push(log_chunk(update));
                    screen.send_update(UpdateIntent::Output { run_id }, cx);
                }
                UpdaterUpdate::Finished { run_id, completion } => {
                    screen.update.runs.remove(&run_id);
                    screen.send_update(UpdateIntent::Finished { run_id, completion }, cx);
                }
            })
        });
    }
}

fn log_chunk(update: LogUpdate) -> LogChunk {
    match update {
        LogUpdate::Lines(lines) => LogChunk::Lines(lines),
        LogUpdate::Dropped(n) => LogChunk::Dropped { n },
        LogUpdate::Truncated(bytes) => LogChunk::Truncated { bytes },
    }
}
