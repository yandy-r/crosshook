//! Import Preset (Classic `CollectionsSidebar` + `CollectionImportReviewModal`):
//! the portal's OpenFile dialog, a preview of the file, and the review modal
//! where the user names the collection, resolves ambiguous entries and sees
//! every launch default before anything is written. Cancel writes nothing.

use crosshook_view_model::library::collection_import::{
    name_taken, ImportDraft, ImportReview, Pick,
};
use crosshook_widgets::overlay::{DialogRole, DismissPolicy, ModalId, ModalSpec, ToastSpec};
use crosshook_widgets::text::one_line;
use std::cell::Cell;
use std::rc::Rc;

use gpui::Context;

use super::super::Shell;
use crate::bridge::call;
use crate::platform::dialogs::{self, FileDialogRequest, FileFilter};

/// The review modal's title (Classic; `collections.spec.ts` finds the dialog by it).
pub(super) const TITLE: &str = "Import collection preset";

/// The open review.
pub(super) struct ImportModal {
    pub(super) modal: Option<ModalId>,
    pub(super) review: ImportReview,
    pub(super) draft: ImportDraft,
    pub(super) busy: bool,
    pub(super) error: Option<String>,
    /// Names already used, refreshed when the sidebar reloads (the render reads it).
    pub(super) taken: Vec<String>,
}

/// One edit from the review's controls.
#[derive(Debug, Clone)]
pub(super) enum ImportEdit {
    Name(String),
    Description(String),
    Pick(usize, Pick),
}

impl Shell {
    /// The sidebar's Import Preset: choose a `.toml` file, preview it, open the review.
    pub fn import_collection_preset(&mut self, cx: &mut Context<Self>) {
        let Some(port) = self.host.collections.clone() else {
            return;
        };
        let Some(chooser) = port.dialogs() else {
            return;
        };
        if self.collections.importing || self.collections.import.borrow().is_some() {
            return;
        }
        self.collections.importing = true;
        let request = FileDialogRequest::open_file(TITLE)
            .filter(FileFilter::new("CrossHook collection preset", &["toml"]));
        let weak = cx.weak_entity();
        // Once a file is picked, the guard stays up until its preview settles, so a
        // second import cannot replace the preview the open review will apply.
        let dispatched = Rc::new(Cell::new(false));
        let picked = dispatched.clone();
        let flow = dialogs::choose(
            chooser,
            &self.overlays,
            request,
            move |paths, _, cx| {
                let Some(path) = paths.into_iter().next() else {
                    return;
                };
                picked.set(true);
                _ = weak.update(cx, |_, cx| {
                    let read = port.preview_import(path);
                    call(cx, read, |shell: &mut Shell, result, cx| {
                        shell.collections.importing = false;
                        match result {
                            Ok(review) => shell.open_import_review(review, cx),
                            Err(error) => {
                                shell.overlays.toast(
                                    ToastSpec::error("Could not read the collection preset")
                                        .body(one_line(&error.message, 300)),
                                    cx,
                                );
                            }
                        }
                        cx.notify();
                    })
                    .detach();
                });
            },
            cx,
        );
        cx.spawn(async move |shell, cx| {
            flow.await;
            if !dispatched.get() {
                // Cancelled or no usable path: nothing is being previewed.
                _ = shell.update(cx, |shell, cx| {
                    shell.collections.importing = false;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn open_import_review(&mut self, review: ImportReview, cx: &mut Context<Self>) {
        if self.collections.import.borrow().is_some() {
            return;
        }
        let draft = ImportDraft::from_review(&review);
        let taken = self.collection_names();
        *self.collections.import.borrow_mut() = Some(ImportModal {
            modal: None,
            review,
            draft,
            busy: false,
            error: None,
            taken,
        });
        let state = self.collections.import.clone();
        let request_state = state.clone();
        let dismiss_state = state.clone();
        let weak = cx.weak_entity();
        let request_weak = weak.clone();
        let dismiss_weak = weak.clone();
        let spec = ModalSpec::new(TITLE)
            .role(DialogRole::Dialog)
            .dismiss(DismissPolicy::DIALOG)
            .width(640.0)
            .initial_focus("name")
            .on_dismiss_request(move |_, _, cx| {
                // An import is being written: keep the review until it settles.
                if request_state.borrow().as_ref().is_some_and(|m| m.busy) {
                    return;
                }
                request_weak.update(cx, Shell::cancel_import_review).ok();
            })
            .on_dismiss(move |_, _, _, cx| {
                let idle = dismiss_state.borrow().as_ref().is_some_and(|m| !m.busy);
                if idle && dismiss_state.borrow_mut().take().is_some() {
                    dismiss_weak.update(cx, Shell::discard_import_preview).ok();
                }
            });
        let inputs = (
            self.collections.import_name_input.clone(),
            self.collections.import_desc_input.clone(),
        );
        let modal = self.overlays.open_modal(
            spec,
            move |mcx, focus, window, cx| {
                super::import_render::draw(&state, &weak, &inputs, mcx, focus, window, cx)
            },
            cx,
        );
        match modal {
            Some(id) => {
                if let Some(open) = self.collections.import.borrow_mut().as_mut() {
                    open.modal = Some(id);
                }
            }
            None => {
                *self.collections.import.borrow_mut() = None;
                self.discard_import_preview(cx);
            }
        }
        cx.notify();
    }

    fn collection_names(&self) -> Vec<String> {
        self.collections
            .rows
            .iter()
            .map(|row| row.name.clone())
            .collect()
    }

    /// The sidebar reloaded: the open review checks names against the new rows.
    pub(super) fn sync_import_taken(&mut self) {
        let taken = self.collection_names();
        if let Some(open) = self.collections.import.borrow_mut().as_mut() {
            open.taken = taken;
        }
    }

    /// Cancel, Close and Escape: close the review and forget the preview; nothing is written.
    pub(super) fn cancel_import_review(&mut self, cx: &mut Context<Self>) {
        if self
            .collections
            .import
            .borrow()
            .as_ref()
            .is_some_and(|m| m.busy)
        {
            return;
        }
        let modal = self
            .collections
            .import
            .borrow_mut()
            .take()
            .and_then(|open| open.modal);
        if let Some(id) = modal {
            self.overlays.close(id, cx);
        }
        self.discard_import_preview(cx);
        cx.notify();
    }

    fn discard_import_preview(&mut self, _cx: &mut Context<Self>) {
        if let Some(port) = &self.host.collections {
            port.discard_import();
        }
    }

    /// Applies one edit from the review's controls.
    pub(super) fn edit_import(&mut self, edit: ImportEdit, cx: &mut Context<Self>) {
        if let Some(open) = self.collections.import.borrow_mut().as_mut() {
            match edit {
                ImportEdit::Name(name) => open.draft.name = name,
                ImportEdit::Description(text) => open.draft.description = text,
                ImportEdit::Pick(index, pick) => {
                    if let Some(slot) = open.draft.picks.get_mut(index) {
                        *slot = pick;
                    }
                }
            }
        }
        cx.notify();
    }

    /// Import collection: creates the collection from the reviewed preview.
    pub(super) fn confirm_import(&mut self, cx: &mut Context<Self>) {
        let Some(port) = self.host.collections.clone() else {
            return;
        };
        let taken = self.collection_names();
        let request = {
            let mut open = self.collections.import.borrow_mut();
            let Some(open) = open.as_mut() else {
                return;
            };
            // Every path (the button and Enter in a field) checks what the button shows.
            if open.busy
                || !open.draft.ready(&open.review)
                || name_taken(&open.draft.name, &taken).is_some()
            {
                return;
            }
            open.busy = true;
            open.error = None;
            (
                open.draft.name.trim().to_owned(),
                open.draft.description(),
                open.draft.resolutions(&open.review),
            )
        };
        cx.notify();
        let (name, description, resolutions) = request;
        let write = port.apply_import(name, description, resolutions);
        call(cx, write, |shell: &mut Shell, result, cx| {
            match result {
                Ok(_) => {
                    let modal = shell
                        .collections
                        .import
                        .borrow_mut()
                        .take()
                        .and_then(|open| open.modal);
                    if let Some(id) = modal {
                        shell.overlays.close(id, cx);
                    }
                    shell
                        .overlays
                        .toast(ToastSpec::success("Collection imported"), cx);
                    shell.reload_collections(cx);
                }
                Err(error) => {
                    if let Some(open) = shell.collections.import.borrow_mut().as_mut() {
                        open.busy = false;
                        open.error = Some(one_line(&error.message, 300));
                    }
                }
            }
            cx.notify();
        })
        .detach();
    }

    /// The open review's draft (tests); `None` when no review is open.
    #[cfg(any(test, feature = "test-support"))]
    pub fn import_draft_for_test(&self) -> Option<ImportDraft> {
        self.collections
            .import
            .borrow()
            .as_ref()
            .map(|open| open.draft.clone())
    }

    /// The open review's launch defaults as drawn (tests).
    #[cfg(any(test, feature = "test-support"))]
    pub fn import_default_lines_for_test(&self) -> Vec<String> {
        self.collections
            .import
            .borrow()
            .as_ref()
            .map(|open| {
                open.review
                    .defaults
                    .iter()
                    .map(String::as_str)
                    .map(super::import_render::default_line)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The name error the open review shows (tests).
    #[cfg(any(test, feature = "test-support"))]
    pub fn import_name_error_for_test(&self) -> Option<String> {
        self.collections
            .import
            .borrow()
            .as_ref()
            .and_then(|open| name_taken(&open.draft.name, &open.taken))
    }
}
