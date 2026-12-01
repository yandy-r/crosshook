//! The flow's two read-only reports: the dry-run preview (Classic's Dry-run, shown in the
//! preview modal and fed to the pipeline detail) and the diagnostic report of the latest own
//! launch (the report modal).
//!
//! Neither logs or toasts their content: the preview's command and env and the report's text can
//! hold secrets or user paths. Failures show a fixed text; copies happen only on a click.

use crosshook_view_model::launch::DiagnosticReport;
use crosshook_view_model::library::SessionId;
use gpui::Context;

use super::LaunchFlow;
use crate::bridge::call;
use crate::screens::launch::{diagnostic_modal, preview_modal, PipelineInputs};

/// The dry-run failure toast's fixed, path-free text.
pub const PREVIEW_FAILED: &str = "The launch preview could not be built.";
/// Shown when a profile reload drops a dry-run in flight.
pub const PREVIEW_STALE: &str = "The profile changed; run Dry-run again.";

impl LaunchFlow {
    /// The diagnostic report of the latest own launch, once its session sent one.
    pub fn diagnostic(&self) -> Option<&DiagnosticReport> {
        self.diagnostic.as_ref()
    }

    /// Whether a dry-run is being built.
    pub fn preview_loading(&self) -> bool {
        self.preview_loading
    }

    /// Whether Dry-run may run now: a loaded target with a buildable request, none in flight.
    pub fn can_preview(&self) -> bool {
        !self.preview_loading
            && self
                .target
                .as_ref()
                .is_some_and(|target| target.context.has_request)
    }

    /// Keeps the report of session `id` when the panel follows it (an own, current launch).
    pub(super) fn record_diagnostic(
        &mut self,
        id: &SessionId,
        report: DiagnosticReport,
        cx: &mut Context<Self>,
    ) {
        if self.panel.read(cx).follows(id) {
            self.diagnostic = Some(report);
            cx.notify();
        }
    }

    /// Opens the report modal of the latest launch.
    pub fn open_diagnostic(&mut self, cx: &mut Context<Self>) {
        let Some(report) = self.diagnostic.clone() else {
            return;
        };
        if diagnostic_modal::open(report, self.host.clipboard.clone(), &self.overlays, cx).is_none()
        {
            tracing::warn!("diagnostic report could not open: overlay stack full");
        }
    }

    /// Builds the dry-run preview of the profile's full request; on success the pipeline detail
    /// shows it and the preview modal opens.
    pub fn request_preview(&mut self, cx: &mut Context<Self>) {
        let Some(name) = self.profile.clone() else {
            return;
        };
        if !self.can_preview() {
            return;
        }
        self.preview_generation += 1;
        let generation = self.preview_generation;
        self.preview_loading = true;
        cx.notify();
        call(
            cx,
            self.host.launch.preview(name),
            move |flow, result, cx| {
                if flow.preview_generation != generation {
                    return;
                }
                flow.preview_loading = false;
                match result {
                    Ok(dry_run) => {
                        flow.panel.update(cx, |panel, cx| {
                            let inputs = PipelineInputs {
                                preview: Some(dry_run.preview.clone()),
                                ..panel.inputs().clone()
                            };
                            panel.set_inputs(inputs, cx);
                        });
                        let clipboard = flow.host.clipboard.clone();
                        if preview_modal::open(dry_run, clipboard, &flow.overlays, cx).is_none() {
                            tracing::warn!("launch preview could not open: overlay stack full");
                        }
                    }
                    Err(error) => {
                        tracing::warn!(kind = ?error.kind, "launch preview failed");
                        flow.toast_info(PREVIEW_FAILED, cx);
                    }
                }
                cx.notify();
            },
        )
        .detach();
    }

    /// Drops a dry-run in flight (profile switch, reload, Hero Detail closed): its reply is
    /// ignored. Returns whether one was in flight.
    pub(super) fn cancel_preview(&mut self) -> bool {
        self.preview_generation += 1;
        std::mem::take(&mut self.preview_loading)
    }

    /// Hero Detail closed: a dry-run in flight no longer opens its modal.
    pub fn hero_closed(&mut self, cx: &mut Context<Self>) {
        if self.cancel_preview() {
            cx.notify();
        }
    }
}
