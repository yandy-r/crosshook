//! The Run EXE/MSI flow's effect plumbing (PR 1, unchanged): Proton
//! discovery, the debounced preview, the confirmation, the start and the
//! run's event stream.

use crosshook_view_model::install::{RunEffect, RunIntent};
use crosshook_widgets::overlay::{ConfirmSpec, ToastSpec};
use crosshook_widgets::r#virtual::LogChunk;
use gpui::Context;

use super::{InstallScreen, PREVIEW_DELAY};
use crate::bridge::{call, stream, LogUpdate, RunFeed, RunUpdate};

impl InstallScreen {
    pub(super) fn run_effect(&mut self, effect: RunEffect, cx: &mut Context<Self>) {
        match effect {
            RunEffect::ListProtonInstalls { request } => {
                let work = self.host.run.list_proton_installs();
                call(cx, work, move |screen, result, cx| {
                    screen.send(RunIntent::ProtonInstallsLoaded { request, result }, cx);
                })
                .detach();
            }
            RunEffect::PickPath { request, field } => {
                let Some(spec) = field.picker() else {
                    return;
                };
                let work = self.host.chooser.choose(spec);
                call(cx, work, move |screen, result, cx| {
                    screen.send(
                        RunIntent::PathPicked {
                            request,
                            field,
                            result,
                        },
                        cx,
                    );
                })
                .detach();
            }
            RunEffect::Preview { seq, request } => {
                let port = self.host.run.clone();
                let delay = cx.background_executor().timer(PREVIEW_DELAY);
                let work = async move {
                    delay.await;
                    port.preview(request).await
                };
                self.preview_task = Some(call(cx, work, move |screen, result, cx| {
                    screen.preview_task = None;
                    screen.send(
                        RunIntent::PreviewLoaded {
                            seq,
                            result: result.map(Box::new),
                        },
                        cx,
                    );
                }));
            }
            RunEffect::ConfirmStart => self.confirm_start(cx),
            RunEffect::Validate {
                generation,
                request,
            } => {
                let work = self.host.run.validate(request);
                call(cx, work, move |screen, outcome, cx| {
                    screen.send(
                        RunIntent::Validated {
                            generation,
                            outcome,
                        },
                        cx,
                    );
                })
                .detach();
            }
            RunEffect::Start {
                generation,
                request,
            } => {
                let work = self.host.run.start(request);
                call(cx, work, move |screen, result, cx| match result {
                    Ok(started) => {
                        let run_id = started.result.run_id.clone();
                        let crate::bridge::StartedRun { result, feed } = started;
                        screen.send(
                            RunIntent::StartFinished {
                                generation,
                                result: Ok(result),
                            },
                            cx,
                        );
                        if screen.model.run_id() == Some(run_id.as_str()) {
                            screen.attach_run(run_id, feed, cx);
                        }
                    }
                    Err(error) => screen.send(
                        RunIntent::StartFinished {
                            generation,
                            result: Err(error),
                        },
                        cx,
                    ),
                })
                .detach();
            }
            RunEffect::CancelRun => {
                call(cx, self.host.run.cancel(), |_, _, _| {}).detach();
            }
            RunEffect::StopRun => {
                call(cx, self.host.run.stop(), |_, _, _| {}).detach();
            }
        }
    }

    fn confirm_start(&mut self, cx: &mut Context<Self>) {
        let spec = ConfirmSpec::new(&self.model.confirm_title(), &self.model.confirm_body())
            .confirm_label("Run");
        let weak = cx.weak_entity();
        let opened = self
            .overlays
            .confirm_then(spec, cx, move |confirmed, _, cx| {
                if confirmed {
                    weak.update(cx, |screen, cx| screen.send(RunIntent::StartConfirmed, cx))
                        .ok();
                }
            });
        if opened.is_none() {
            self.overlays.toast(
                ToastSpec::error("Close the open dialog before running the executable"),
                cx,
            );
        }
    }

    fn attach_run(&mut self, run_id: String, feed: RunFeed, cx: &mut Context<Self>) {
        self.runs.ensure(run_id.clone(), || {
            stream(cx, feed, move |screen, update, cx| match update {
                RunUpdate::Log { run_id, update } => {
                    if screen.model.run_id() != Some(run_id.as_str()) {
                        return;
                    }
                    screen.log.push(log_chunk(update));
                    screen.send(RunIntent::Output { run_id }, cx);
                }
                RunUpdate::Finished { run_id, completion } => {
                    screen.runs.remove(&run_id);
                    screen.send(RunIntent::Finished { run_id, completion }, cx);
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
