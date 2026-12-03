//! The view modal's Export Preset (Classic `exportCollectionPreset`): the
//! portal's SaveFile dialog (typed-path fallback when the portal is missing),
//! then the checked write through the bridge. The modal stays open meanwhile so
//! a failure shows in it, as in Classic.

use std::cell::Cell;
use std::rc::Rc;

use crosshook_widgets::overlay::ToastSpec;
use crosshook_widgets::text::one_line;
use gpui::Context;

use super::super::super::Shell;
use crate::bridge::call;
use crate::platform::dialogs::{self, FileDialogRequest, FileFilter};

/// The file name the chooser proposes (Classic `defaultPath`).
pub(super) const SUGGESTED_NAME: &str = "collection.crosshook-collection.toml";

impl Shell {
    /// Opens the save chooser for the open collection, then writes its preset.
    pub(super) fn export_collection_view(&mut self, cx: &mut Context<Self>) {
        let Some(port) = self.host.collections.clone() else {
            return;
        };
        let Some(chooser) = port.dialogs() else {
            return;
        };
        let id = {
            let mut view = self.collections.view.borrow_mut();
            let Some(view) = view.as_mut() else {
                return;
            };
            if view.busy || view.exporting || view.defaults.saving {
                return;
            }
            view.exporting = true;
            view.error = None;
            view.row.id.clone()
        };
        cx.notify();
        let request =
            FileDialogRequest::save_file("Export collection preset", Some(SUGGESTED_NAME))
                .filter(FileFilter::new("CrossHook collection preset", &["toml"]));
        let weak = cx.weak_entity();
        let dispatched = Rc::new(Cell::new(false));
        let picked = dispatched.clone();
        let flow = dialogs::choose(
            chooser,
            &self.overlays,
            request,
            move |paths, mode, cx| {
                let Some(path) = paths.into_iter().next() else {
                    return;
                };
                picked.set(true);
                _ = weak.update(cx, |_, cx| {
                    let write = port.export(id.clone(), path, mode);
                    call(cx, write, move |shell: &mut Shell, result, cx| {
                        shell.finish_collection_export(&id, result.map(|_| ()), cx);
                    })
                    .detach();
                });
            },
            cx,
        );
        cx.spawn(async move |shell, cx| {
            flow.await;
            if !dispatched.get() {
                // Cancelled or no usable path: unlock the modal, write nothing.
                _ = shell.update(cx, |shell, cx| {
                    if let Some(view) = shell.collections.view.borrow_mut().as_mut() {
                        view.exporting = false;
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn finish_collection_export(
        &mut self,
        id: &str,
        result: Result<(), crosshook_view_model::ServiceError>,
        cx: &mut Context<Self>,
    ) {
        if let Some(view) = self.collections.view.borrow_mut().as_mut() {
            if view.row.id == id {
                view.exporting = false;
                if let Err(error) = &result {
                    view.error = Some(one_line(&error.message, 200));
                }
            }
        }
        if result.is_ok() {
            self.overlays
                .toast(ToastSpec::success("Collection preset exported"), cx);
        }
        cx.notify();
    }
}
