//! Install & Run (YAN-901). PR 1 exposes only Run EXE/MSI; Install and
//! Update stay hidden until their complete native flows land.
//!
//! The pure [`RunExecutableModel`] owns form and job state. gpui owns only
//! text/select state, the bounded [`LogViewState`], and one event task per
//! `run_id`. The production port is `bridge::AppInstall`; tests inject a fake.

mod fields;
mod render;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use crosshook_view_model::install::{RunEffect, RunExecutableModel, RunIntent};
use crosshook_view_model::ViewModel as _;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::form::{SelectState, TextInputState};
use crosshook_widgets::overlay::{ConfirmSpec, Overlays, ToastSpec};
use crosshook_widgets::r#virtual::{LogChunk, LogViewState};
use gpui::{AnyElement, App, AppContext as _, Context, Entity, ScrollHandle, Task, Window};

use crate::bridge::{
    call, stream, FileChooser, Keyed, LogUpdate, RunExecutablePort, RunFeed, RunUpdate,
};
use crate::platform::clipboard::Clipboard;

/// Prefix of every focus id on the page.
pub const FOCUS_PREFIX: &str = "install.";
/// Classic's preview debounce.
const PREVIEW_DELAY: Duration = Duration::from_millis(400);

/// What the page needs from outside the view.
#[derive(Clone)]
pub struct InstallHost {
    /// Run-executable service calls.
    pub run: Rc<dyn RunExecutablePort>,
    /// Host-normalizing portal file and directory chooser.
    pub chooser: Rc<dyn FileChooser>,
    /// Clipboard used by the log's explicit copy actions.
    pub clipboard: Rc<dyn Clipboard>,
}

/// The native Install & Run screen.
pub struct InstallScreen {
    model: RunExecutableModel,
    host: InstallHost,
    overlays: Overlays,
    texts: HashMap<crosshook_view_model::install::RunField, Entity<TextInputState>>,
    proton_select: Entity<SelectState>,
    log: LogViewState,
    runs: Keyed<String, Task<()>>,
    preview_task: Option<Task<()>>,
    detail_open: bool,
    copy_status: Option<String>,
    scroll: ScrollHandle,
}

impl InstallScreen {
    /// Builds the Run EXE/MSI screen and starts Proton discovery.
    pub fn new(
        host: InstallHost,
        overlays: Overlays,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let texts = crosshook_view_model::install::RunField::EDITABLE
            .into_iter()
            .map(|field| (field, cx.new(|cx| TextInputState::new(window, cx))))
            .collect();
        let mut screen = Self {
            model: RunExecutableModel::new(),
            host,
            overlays,
            texts,
            proton_select: cx.new(|_| SelectState::new()),
            log: LogViewState::default(),
            runs: Keyed::default(),
            preview_task: None,
            detail_open: false,
            copy_status: None,
            scroll: ScrollHandle::new(),
        };
        screen.send(RunIntent::Mount, cx);
        screen
    }

    /// The view-model (tests and the renderer).
    pub fn model(&self) -> &RunExecutableModel {
        &self.model
    }

    /// The page's scroller, for focus reveal.
    pub fn scroll_handle(&self) -> &ScrollHandle {
        &self.scroll
    }

    /// Opens or closes the preview's wrapper/environment details.
    pub fn toggle_detail(&mut self, cx: &mut Context<Self>) {
        if self.model.preview().is_some() {
            self.detail_open = !self.detail_open;
            cx.notify();
        }
    }

    /// Copies one preview environment group on an explicit activation.
    pub fn copy_group(&mut self, index: usize, cx: &mut Context<Self>) {
        use crate::screens::launch::pipeline::detail::{copied_status, DetailModel};

        let Some(preview) = self.model.preview() else {
            return;
        };
        let detail = DetailModel::new(preview);
        let Some(group) = detail.groups.get(index) else {
            return;
        };
        self.host.clipboard.write_text(&group.clipboard_text(), cx);
        self.copy_status = Some(copied_status(group));
        cx.notify();
    }

    /// Reduces `intent` and runs every effect in order.
    pub fn send(&mut self, intent: RunIntent, cx: &mut Context<Self>) {
        if matches!(
            intent,
            RunIntent::SetField { .. } | RunIntent::PreviewLoaded { .. } | RunIntent::Reset
        ) {
            self.copy_status = None;
        }
        let clear_run = matches!(intent, RunIntent::StartConfirmed | RunIntent::Reset);
        if clear_run {
            self.runs = Keyed::default();
            self.log = LogViewState::default();
        }
        if matches!(intent, RunIntent::Reset) {
            self.preview_task = None;
        }
        let effects = self.model.reduce(intent);
        if self.model.preview().is_none() {
            self.detail_open = false;
        }
        for effect in effects {
            self.run_effect(effect, cx);
        }
        cx.notify();
    }

    fn run_effect(&mut self, effect: RunEffect, cx: &mut Context<Self>) {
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

    /// Number of live job subscriptions (tests).
    #[cfg(test)]
    fn run_task_count(&self) -> usize {
        self.runs.len()
    }
}

fn log_chunk(update: LogUpdate) -> LogChunk {
    match update {
        LogUpdate::Lines(lines) => LogChunk::Lines(lines),
        LogUpdate::Dropped(n) => LogChunk::Dropped { n },
        LogUpdate::Truncated(bytes) => LogChunk::Truncated { bytes },
    }
}

/// Builds the page content and registers its controls with `focus`.
pub fn build(
    screen: &Entity<InstallScreen>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    render::build(screen, focus, window, cx)
}
