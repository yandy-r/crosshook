//! Launcher export for the open profile (M4-08; Classic `LauncherExport`
//! and `LauncherPreviewModal`): "Export Launcher…" in the actions bar opens
//! a dialog with the launcher name, the profile's facts and the export
//! status; Preview opens the generated script and desktop entry over it,
//! each with Copy and Save (portal save dialog, typed-path fallback).
//!
//! State lives in the pure [`LauncherExportModel`]. Service effects run
//! through the attached runner (`bridge::AppLauncherExport`); the clipboard
//! and the save dialog run here. Delete opens a destructive confirm;
//! results post to the window's toast queue. Pending edits are written
//! before the dialog opens, so the launcher matches what the editor shows.
//!
//! The dialogs draw from a shared [`LauncherState`] (not the workspace
//! entity), because a standalone workspace draws its overlays while it
//! renders.

use std::cell::RefCell;
use std::rc::Rc;

use crosshook_view_model::file_dialog::SaveMode;
use crosshook_view_model::profile::launcher_export::{
    LauncherExportEffect, LauncherExportIntent, LauncherExportModel, PreviewFile,
};
use crosshook_view_model::ViewModel as _;
use crosshook_widgets::form::TextInputState;
use crosshook_widgets::overlay::{ConfirmSpec, ModalId, ToastSpec};
use crosshook_widgets::text::one_line;
use gpui::{AppContext as _, Context, Entity, Task, Window};

use super::launcher_dialog;
use super::{ProfileWorkspaceView, UNSAVED};
use crate::bridge::{call, EffectRunner};
use crate::platform::clipboard::{Clipboard, CopyOutcome};
use crate::platform::dialogs::{self, FileDialogRequest, FileDialogs, FileFilter};

/// Focus suffix of the actions bar button.
pub const LAUNCHER_ACTION: &str = "launcher";

/// What the dialogs draw, shared with their content builders.
pub(super) struct LauncherState {
    pub(super) model: LauncherExportModel,
    pub(super) input: Entity<TextInputState>,
    pub(super) copy_unconfirmed: bool,
    modal: Option<ModalId>,
    preview: Option<ModalId>,
    confirm_shown: u64,
    notice_shown: u64,
}

/// The attached launcher export services and state.
pub(super) struct LauncherHost {
    runner: Rc<dyn EffectRunner<LauncherExportModel>>,
    clipboard: Rc<dyn Clipboard>,
    dialogs: Rc<dyn FileDialogs>,
    pub(super) state: Rc<RefCell<LauncherState>>,
    /// The save dialog flow; dropping it abandons the dialog.
    save: Option<Task<()>>,
}

impl ProfileWorkspaceView {
    /// Enables "Export Launcher…" with service effects from `runner`, the
    /// preview's Copy through `clipboard` and its Save through `dialogs`.
    pub fn attach_launcher_export(
        &mut self,
        runner: Rc<dyn EffectRunner<LauncherExportModel>>,
        clipboard: Rc<dyn Clipboard>,
        dialogs: Rc<dyn FileDialogs>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| TextInputState::new(window, cx));
        self.launcher = Some(LauncherHost {
            runner,
            clipboard,
            dialogs,
            state: Rc::new(RefCell::new(LauncherState {
                model: LauncherExportModel::new(),
                input,
                copy_unconfirmed: false,
                modal: None,
                preview: None,
                confirm_shown: 0,
                notice_shown: 0,
            })),
            save: None,
        });
        cx.notify();
    }

    /// Whether launcher export is attached.
    pub fn has_launcher_export(&self) -> bool {
        self.launcher.is_some()
    }

    /// The launcher export model, when attached (tests and the dialogs).
    pub fn launcher_model(&self) -> Option<LauncherExportModel> {
        self.launcher
            .as_ref()
            .map(|host| host.state.borrow().model.clone())
    }

    /// Opens the launcher export dialog for the open profile once its
    /// pending edits are written.
    pub fn request_launcher_export(&mut self, cx: &mut Context<Self>) {
        if self.launcher.is_none() {
            return;
        }
        let Some(name) = self.actionable(cx) else {
            return;
        };
        let weak = cx.weak_entity();
        self.editor.update(cx, |editor, cx| {
            editor.settle_then(cx, move |_, saved, cx| {
                cx.defer(move |cx| {
                    weak.update(cx, |view, cx| {
                        let same = view.actionable(cx).as_deref() == Some(name.as_str());
                        if !saved {
                            view.toast_error(UNSAVED.to_owned(), cx);
                        } else if same {
                            view.open_launcher_dialog(name, cx);
                        }
                    })
                    .ok();
                });
            });
        });
    }

    fn open_launcher_dialog(&mut self, profile: String, cx: &mut Context<Self>) {
        let Some(host) = &self.launcher else {
            return;
        };
        if host.state.borrow().modal.is_some() {
            return;
        }
        let state = host.state.clone();
        let opened = launcher_dialog::open_main(&self.overlays, state, cx.weak_entity(), cx);
        if opened.is_none() {
            self.toast_error("Close the open dialog first.".to_owned(), cx);
            return;
        }
        host.state.borrow_mut().modal = opened;
        self.launcher_send(LauncherExportIntent::Open(profile), cx);
    }

    /// The main dialog closed.
    pub(super) fn launcher_dialog_closed(&mut self, cx: &mut Context<Self>) {
        if let Some(host) = &self.launcher {
            host.state.borrow_mut().modal = None;
        }
        cx.notify();
    }

    /// The preview dialog closed.
    pub(super) fn launcher_preview_closed(&mut self, cx: &mut Context<Self>) {
        if let Some(host) = &self.launcher {
            let mut state = host.state.borrow_mut();
            state.preview = None;
            state.copy_unconfirmed = false;
        }
        self.launcher_send(LauncherExportIntent::ClosePreview, cx);
    }

    /// Reduces `intent` and runs its effects: the clipboard and the save
    /// dialog here, the rest through the runner.
    pub fn launcher_send(&mut self, intent: LauncherExportIntent, cx: &mut Context<Self>) {
        let Some(host) = &self.launcher else {
            return;
        };
        let effects = host.state.borrow_mut().model.reduce(intent);
        cx.notify();
        self.observe_launcher(cx);
        for effect in effects {
            self.run_launcher_effect(effect, cx);
        }
    }

    fn run_launcher_effect(&mut self, effect: LauncherExportEffect, cx: &mut Context<Self>) {
        let Some(host) = &self.launcher else {
            return;
        };
        match effect {
            LauncherExportEffect::Copy { file, text } => {
                let confirmed = host.clipboard.copy_text(&text, cx) == CopyOutcome::Confirmed;
                host.state.borrow_mut().copy_unconfirmed = !confirmed;
                if confirmed {
                    self.overlays
                        .toast(ToastSpec::success(format!("{} copied", file.noun())), cx);
                }
            }
            LauncherExportEffect::ChooseSave {
                file,
                suggested_name,
            } => self.choose_save(file, &suggested_name, cx),
            effect => {
                call(
                    cx,
                    host.runner.run(effect),
                    |view: &mut Self, answer, cx| {
                        if let Some(intent) = answer {
                            view.launcher_send(intent, cx);
                        }
                    },
                )
                .detach();
            }
        }
    }

    /// Opens the save dialog; a pick answers `SaveChosen(Some)`, and a flow
    /// that ends without one (cancel, unresolved typed path) `None`.
    fn choose_save(&mut self, file: PreviewFile, suggested: &str, cx: &mut Context<Self>) {
        let Some(host) = &self.launcher else {
            return;
        };
        let request = save_request(file, suggested);
        let picked = Rc::new(std::cell::Cell::new(false));
        let weak = cx.weak_entity();
        let flow = {
            let picked = picked.clone();
            let weak = weak.clone();
            dialogs::choose(
                host.dialogs.clone(),
                &self.overlays,
                request,
                move |paths, mode, cx| {
                    picked.set(true);
                    let choice = paths
                        .into_iter()
                        .next()
                        .map(|path| (path, mode == SaveMode::Replace));
                    weak.update(cx, |view, cx| {
                        view.launcher_send(LauncherExportIntent::SaveChosen(choice), cx);
                    })
                    .ok();
                },
                cx,
            )
        };
        let watcher = cx.spawn(async move |_, cx| {
            flow.await;
            if !picked.get() {
                weak.update(cx, |view, cx| {
                    view.launcher_send(LauncherExportIntent::SaveChosen(None), cx);
                })
                .ok();
            }
        });
        if let Some(host) = self.launcher.as_mut() {
            host.save = Some(watcher);
        }
    }

    /// Opens the preview, the delete confirm and the notices the model asks
    /// for, each once.
    fn observe_launcher(&mut self, cx: &mut Context<Self>) {
        let Some(host) = &self.launcher else {
            return;
        };
        let state = host.state.clone();
        let (notice, confirm, preview_wanted, preview_open, name) = {
            let mut s = state.borrow_mut();
            let notice = s
                .model
                .notice()
                .filter(|n| n.seq != s.notice_shown)
                .cloned();
            if let Some(n) = &notice {
                s.notice_shown = n.seq;
            }
            let confirm = s.model.confirm().filter(|seq| *seq != s.confirm_shown);
            if let Some(seq) = confirm {
                s.confirm_shown = seq;
            }
            (
                notice,
                confirm,
                s.model.preview().is_some(),
                s.preview,
                s.model.name().to_owned(),
            )
        };
        if let Some(notice) = notice {
            let spec = if notice.failed {
                ToastSpec::error(notice.title)
            } else {
                ToastSpec::success(notice.title)
            };
            let spec = match notice.body {
                Some(body) => spec.body(body),
                None => spec,
            };
            self.overlays.toast(spec, cx);
        }
        if confirm.is_some() {
            self.open_delete_confirm(&name, cx);
        }
        match (preview_wanted, preview_open) {
            (true, None) => {
                let id = launcher_dialog::open_preview(
                    &self.overlays,
                    state.clone(),
                    cx.weak_entity(),
                    cx,
                );
                if id.is_none() {
                    self.toast_error("Close the open dialog first.".to_owned(), cx);
                    let weak = cx.weak_entity();
                    cx.defer(move |cx| {
                        weak.update(cx, |view, cx| {
                            view.launcher_send(LauncherExportIntent::ClosePreview, cx);
                        })
                        .ok();
                    });
                }
                state.borrow_mut().preview = id;
            }
            (false, Some(id)) => {
                state.borrow_mut().preview = None;
                self.overlays.close(id, cx);
            }
            _ => {}
        }
    }

    fn open_delete_confirm(&mut self, name: &str, cx: &mut Context<Self>) {
        let spec = ConfirmSpec::destructive(
            "Delete launcher?",
            &format!(
                "This deletes the launcher script and desktop entry of ‘{}’. Files CrossHook did not write are kept. The profile is not changed.",
                one_line(name, 80)
            ),
            "Delete",
        );
        let weak = cx.weak_entity();
        let opened = self.overlays.confirm_then(spec, cx, {
            let weak = weak.clone();
            move |confirmed, _, cx| {
                weak.update(cx, |view, cx| {
                    view.launcher_send(LauncherExportIntent::AnswerDelete(confirmed), cx);
                })
                .ok();
            }
        });
        if opened.is_none() {
            self.overlays.toast(
                ToastSpec::error("Could not open the confirmation")
                    .body("Close the open dialogs and try again. Nothing was deleted."),
                cx,
            );
            cx.defer(move |cx| {
                weak.update(cx, |view, cx| {
                    view.launcher_send(LauncherExportIntent::AnswerDelete(false), cx);
                })
                .ok();
            });
        }
    }
}

/// The portal request for saving `file` as `suggested`.
pub(super) fn save_request(file: PreviewFile, suggested: &str) -> FileDialogRequest {
    let (title, label) = match file {
        PreviewFile::Script => ("Save launcher script", "Shell scripts"),
        PreviewFile::DesktopEntry => ("Save desktop entry", "Desktop entries"),
    };
    FileDialogRequest::save_file(title, Some(suggested))
        .filter(FileFilter::new(label, &[file.extension()]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::dialogs::DialogKind;

    #[test]
    fn save_requests_suggest_the_exported_name_and_one_filter() {
        let request = save_request(PreviewFile::DesktopEntry, "crosshook-x-trainer.desktop");
        assert_eq!(
            request.kind,
            DialogKind::SaveFile {
                suggested_name: Some("crosshook-x-trainer.desktop".into())
            }
        );
        assert_eq!(
            request.filters,
            [FileFilter::new("Desktop entries", &["desktop"])]
        );
        assert_eq!(
            request.recent, None,
            "launcher files are not recent game files"
        );
    }
}
