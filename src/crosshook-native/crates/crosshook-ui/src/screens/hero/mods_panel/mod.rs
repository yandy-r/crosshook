//! Per-profile mod registry and coexistence section in Hero Detail's Trainer tab.

mod form;
mod review;
mod view;

use std::rc::Rc;

use crate::bridge::hero_mods::{ModCategory, ProfileModRecord};
use crosshook_view_model::ServiceError;
use crosshook_widgets::overlay::{ModalId, Overlays};
use gpui::{App, Context, Task};

use crate::bridge::call;
use crate::bridge::hero_mods::{ModWrite, ModsPort, ModsSnapshot};

pub(super) use view::build;

pub(super) struct ModsPanel {
    port: Rc<dyn ModsPort>,
    overlays: Option<Overlays>,
    profile: Option<String>,
    generation: u64,
    snapshot: Option<Result<ModsSnapshot, ServiceError>>,
    read: Option<Task<()>>,
    scan: Option<Task<()>>,
    modal: Option<ModalId>,
    writing: Option<String>,
    errors: Vec<String>,
    form: Option<form::ModForm>,
}

impl ModsPanel {
    pub(super) fn new(port: Rc<dyn ModsPort>) -> Self {
        Self {
            port,
            overlays: None,
            profile: None,
            generation: 0,
            snapshot: None,
            read: None,
            scan: None,
            modal: None,
            writing: None,
            errors: Vec::new(),
            form: None,
        }
    }

    pub(super) fn set_overlays(&mut self, overlays: Overlays) {
        self.overlays = Some(overlays);
    }

    pub(super) fn select(&mut self, profile: Option<String>, cx: &mut Context<Self>) {
        if self.profile == profile {
            return;
        }
        self.profile = profile;
        self.generation += 1;
        self.snapshot = None;
        self.read = None;
        self.scan = None;
        self.form = None;
        self.errors.clear();
        self.close_review(cx);
        self.reload(cx);
        cx.notify();
    }

    pub(super) fn reload(&mut self, cx: &mut Context<Self>) {
        if let Some(profile) = self.profile.clone() {
            self.read = Some(call(cx, self.port.read(profile), |panel, result, cx| {
                panel.read = None;
                panel.snapshot = Some(result);
                cx.notify();
            }));
        }
    }

    fn ready(&self) -> bool {
        matches!(&self.snapshot, Some(Ok(result)) if result.registry.available)
            && self.read.is_none()
            && self.writing.is_none()
            && self.scan.is_none()
    }

    fn detect(&mut self, cx: &mut Context<Self>) {
        if !self.ready() || self.modal.is_some() || self.form.is_some() {
            return;
        }
        let Some(profile) = self.profile.clone() else {
            return;
        };
        self.errors.clear();
        self.scan = Some(call(cx, self.port.detect(profile), |panel, result, cx| {
            panel.scan = None;
            match result {
                Ok(report) => panel.open_review(report, cx),
                Err(error) => panel.errors.push(error.message),
            }
            cx.notify();
        }));
        cx.notify();
    }

    fn close_review(&mut self, cx: &mut App) {
        if let (Some(overlays), Some(id)) = (&self.overlays, self.modal.take()) {
            overlays.close(id, cx);
        }
    }

    fn write(&mut self, action: ModWrite, cx: &mut Context<Self>) {
        if !self.ready() {
            return;
        }
        let Some(profile) = self.profile.clone() else {
            return;
        };
        self.errors.clear();
        self.writing = Some(profile.clone());
        let generation = self.generation;
        call(
            cx,
            self.port.write(profile.clone(), action),
            move |panel, result, cx| {
                panel.writing = None;
                if generation == panel.generation {
                    match result {
                        Ok(()) => panel.form = None,
                        Err(error) => panel.errors.push(error.message),
                    }
                }
                if panel.profile.as_ref() == Some(&profile) {
                    panel.reload(cx);
                }
                cx.notify();
            },
        )
        .detach();
        cx.notify();
    }
}

const CATEGORIES: [(ModCategory, &str); 4] = [
    (ModCategory::OverlayInjection, "Overlay / injection"),
    (ModCategory::ScriptExtender, "Script extender"),
    (ModCategory::FileReplacement, "File replacement"),
    (ModCategory::Other, "Other"),
];

fn category_label(category: ModCategory) -> &'static str {
    CATEGORIES
        .iter()
        .find(|(value, _)| *value == category)
        .map_or("Other", |(_, label)| label)
}

fn record_input(entry: &ProfileModRecord) -> crate::bridge::hero_mods::ProfileModInput {
    crate::bridge::hero_mods::ProfileModInput {
        name: entry.name.clone(),
        category: entry.category,
        paths: entry.paths.clone(),
        enabled: entry.enabled,
        source_url: entry.source_url.clone(),
        provenance: entry.provenance,
    }
}
