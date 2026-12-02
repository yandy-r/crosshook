//! Lutris import effects and the Install screen's one event-driven batch feed.

use std::cell::Cell;
use std::rc::Rc;

use crosshook_view_model::install::{LutrisImportEffect, LutrisImportIntent, LutrisImportModel};
use crosshook_view_model::{ServiceError, ServiceErrorKind, ViewModel as _};
use gpui::{Context, ScrollHandle, Task};

use super::InstallScreen;
use crate::bridge::{
    call, stream, LutrisImportUpdate as FeedUpdate, PreparedLutris, StartedLutrisImport,
};
use crosshook_widgets::overlay::ModalId;

/// The Install route's runtime-only Lutris state.
pub(super) struct LutrisPanel {
    pub model: LutrisImportModel,
    /// The mapped entries of the current preview, opaque outside the bridge.
    prepared: Option<PreparedLutris>,
    prepare_request: Option<u64>,
    pub(super) modal: Option<ModalId>,
    pub(super) scroll: ScrollHandle,
    feed: Option<Task<()>>,
    job_id: Option<String>,
    /// One deferred Results-focus retry, reset whenever the stage changes.
    pub(super) results_focus_retry: Rc<Cell<bool>>,
}

impl LutrisPanel {
    pub fn new() -> Self {
        Self {
            model: LutrisImportModel::new(),
            prepared: None,
            prepare_request: None,
            modal: None,
            scroll: ScrollHandle::new(),
            feed: None,
            job_id: None,
            results_focus_retry: Rc::new(Cell::new(false)),
        }
    }

    #[cfg(test)]
    pub(crate) fn feed_count(&self) -> usize {
        usize::from(self.feed.is_some())
    }
}

impl InstallScreen {
    /// The pure Lutris model (renderer and tests).
    pub fn lutris_model(&self) -> &LutrisImportModel {
        &self.lutris.model
    }

    /// Reduces one Lutris intent and executes its effects in order.
    pub fn send_lutris(&mut self, intent: LutrisImportIntent, cx: &mut Context<Self>) {
        let effects = self.lutris.model.reduce(intent);
        if self.lutris.model.stage() != crosshook_view_model::install::LutrisImportStage::Results {
            self.lutris.results_focus_retry.set(false);
        }
        for effect in effects {
            self.lutris_effect(effect, cx);
        }
        self.sync_lutris_modal(cx);
        cx.notify();
    }

    fn lutris_effect(&mut self, effect: LutrisImportEffect, cx: &mut Context<Self>) {
        match effect {
            LutrisImportEffect::Prepare { request, directory } => {
                self.lutris.prepare_request = Some(request);
                self.lutris.prepared = None;
                let Some(port) = self.host.lutris.clone() else {
                    self.send_lutris(
                        LutrisImportIntent::Prepared {
                            request,
                            result: Err(unavailable()),
                        },
                        cx,
                    );
                    return;
                };
                let work = port.prepare(directory);
                call(cx, work, move |screen, result, cx| {
                    screen.lutris_prepared(request, result, cx);
                })
                .detach();
            }
            LutrisImportEffect::PickDirectory { request, picker } => {
                let work = self.host.chooser.choose(picker);
                call(cx, work, move |screen, result, cx| {
                    screen.send_lutris(LutrisImportIntent::DirectoryPicked { request, result }, cx);
                })
                .detach();
            }
            LutrisImportEffect::OpenModal => {}
            LutrisImportEffect::StartImport { request, indices } => {
                let Some(port) = self.host.lutris.clone() else {
                    self.send_lutris(
                        LutrisImportIntent::ImportFinished {
                            request,
                            result: Err(unavailable()),
                        },
                        cx,
                    );
                    return;
                };
                let Some(prepared) = self.lutris.prepared.clone() else {
                    self.send_lutris(
                        LutrisImportIntent::ImportFinished {
                            request,
                            result: Err(unavailable()),
                        },
                        cx,
                    );
                    return;
                };
                let work = port.start(prepared, indices);
                call(cx, work, move |screen, result, cx| match result {
                    Ok(started) => screen.attach_lutris_import(request, started, cx),
                    Err(error) => screen.send_lutris(
                        LutrisImportIntent::ImportFinished {
                            request,
                            result: Err(error),
                        },
                        cx,
                    ),
                })
                .detach();
            }
            LutrisImportEffect::CloseModal => {
                self.lutris.prepare_request = None;
                self.lutris.prepared = None;
            }
        }
    }

    pub(super) fn lutris_prepared(
        &mut self,
        request: u64,
        result: Result<PreparedLutris, ServiceError>,
        cx: &mut Context<Self>,
    ) {
        // A late answer must not replace the mapped entries of a newer
        // preview even though the pure model will ignore its display rows.
        if self.lutris.prepare_request == Some(request) {
            self.lutris.prepared = result
                .as_ref()
                .ok()
                .filter(|prepared| prepared.preview().lutris_root.is_some())
                .cloned();
        }
        let result = result.map(|prepared| prepared.preview().clone());
        self.send_lutris(LutrisImportIntent::Prepared { request, result }, cx);
    }

    fn attach_lutris_import(
        &mut self,
        request: u64,
        started: StartedLutrisImport,
        cx: &mut Context<Self>,
    ) {
        if self.lutris.model.import_request() != Some(request) {
            return;
        }
        let StartedLutrisImport { job_id, feed } = started;
        self.lutris.job_id = Some(job_id.clone());
        self.lutris.feed = Some(stream(cx, feed, move |screen, update, cx| {
            if screen.lutris.model.import_request() != Some(request)
                || screen.lutris.job_id.as_deref() != Some(update_job_id(&update))
            {
                return;
            }
            match update {
                FeedUpdate::Progress { progress, .. } => {
                    screen.send_lutris(LutrisImportIntent::Progress { request, progress }, cx);
                }
                FeedUpdate::Finished { result, .. } => {
                    screen.lutris.feed.take();
                    screen.lutris.job_id = None;
                    screen.send_lutris(LutrisImportIntent::ImportFinished { request, result }, cx);
                }
            }
        }));
    }

    #[cfg(test)]
    pub(crate) fn lutris_feed_count(&self) -> usize {
        self.lutris.feed_count()
    }
}

fn update_job_id(update: &FeedUpdate) -> &str {
    match update {
        FeedUpdate::Progress { job_id, .. } | FeedUpdate::Finished { job_id, .. } => job_id,
    }
}

fn unavailable() -> ServiceError {
    ServiceError::new(
        ServiceErrorKind::Unavailable,
        "Lutris import is not available.",
    )
}
