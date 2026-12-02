//! The rename dialog (F2, the actions bar, the context menu): inline
//! validation as the user types (empty, unchanged, invalid file-name
//! characters, a name already taken), backend refusals shown under the
//! field, the success toast with Undo.

use crosshook_view_model::profile::editor::OpenTarget;
use crosshook_view_model::ServiceErrorKind;
use crosshook_widgets::focus::Zone;
use crosshook_widgets::form::{Field, FieldStatus, TextInput, TextInputState};
use crosshook_widgets::overlay::{DialogRole, DismissPolicy, ModalId, ModalSpec, ToastSpec};
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::ButtonVariant;
use crosshook_widgets::theme::Theme;
use gpui::{Context, Entity, IntoElement as _, SharedString};

use super::rules::{check_rename, name_taken, RenameCheck};
use super::{Busy, ProfileWorkspaceView, WorkspaceEvent};
use crate::bridge::{call, INVALID_NAME};
use crate::screens::profiles::dialogs;

/// The rename toast's Undo action id.
const UNDO_ACTION: &str = "profile-rename-undo";
/// Dialog title.
pub const TITLE: &str = "Rename Profile";
/// Focus suffix of the name field.
pub const NAME_FIELD: &str = "name";
/// Focus suffix of the Rename button.
pub const CONFIRM: &str = "rename";

pub(super) struct RenameDialog {
    modal: Option<ModalId>,
    original: String,
    input: Entity<TextInputState>,
    value: String,
    names: Vec<String>,
    /// A refusal from the backend for the value it was given.
    refused: Option<(String, String)>,
    renaming: bool,
}

impl RenameDialog {
    fn check(&self) -> RenameCheck {
        if let Some((value, message)) = &self.refused {
            if *value == self.value {
                return RenameCheck::Invalid(message.clone());
            }
        }
        check_rename(&self.value, &self.original, &self.names)
    }
}

impl ProfileWorkspaceView {
    /// Opens the rename dialog for the open profile.
    pub fn request_rename(&mut self, cx: &mut Context<Self>) {
        let Some(name) = self.actionable(cx) else {
            return;
        };
        let input = self.rename_input.clone();
        *self.rename.borrow_mut() = Some(RenameDialog {
            modal: None,
            original: name.clone(),
            input,
            value: name,
            names: Vec::new(),
            refused: None,
            renaming: false,
        });
        call(cx, self.actions.list(), |view: &mut Self, names, cx| {
            if let (Some(dialog), Ok(names)) = (view.rename.borrow_mut().as_mut(), names) {
                dialog.names = names;
            }
            cx.notify();
        })
        .detach();
        self.open_rename_modal(cx);
    }

    fn open_rename_modal(&mut self, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        let on_close = cx.weak_entity();
        let state = self.rename.clone();
        let spec = ModalSpec::new(TITLE)
            .role(DialogRole::Dialog)
            .dismiss(DismissPolicy::DIALOG)
            .initial_focus(NAME_FIELD)
            .on_dismiss(move |_, _, _, cx| {
                on_close
                    .update(cx, |view, cx| {
                        let idle = view.rename.borrow().as_ref().is_some_and(|d| !d.renaming);
                        if idle {
                            *view.rename.borrow_mut() = None;
                            if view.busy == Some(Busy::Renaming) {
                                view.set_busy(None, cx);
                            }
                        }
                        cx.notify();
                    })
                    .ok();
            });
        let modal = self.overlays.open_modal(
            spec,
            move |mcx, focus, window, cx| {
                let theme = Theme::global(cx).clone();
                let (input, value, check, renaming) = {
                    let dialog = state.borrow();
                    let Some(dialog) = dialog.as_ref() else {
                        return gpui::div().into_any_element();
                    };
                    (
                        dialog.input.clone(),
                        dialog.value.clone(),
                        dialog.check(),
                        dialog.renaming,
                    )
                };
                let error = match &check {
                    RenameCheck::Invalid(message) => Some(message.clone()),
                    _ => None,
                };
                let can_confirm = matches!(check, RenameCheck::Ok(_)) && !renaming;
                let change = weak.clone();
                let submit = weak.clone();
                let field_id = mcx.focus_id(NAME_FIELD).as_str().to_owned();
                let field = TextInput::new(field_id.clone(), &input, value)
                    .label("New Name")
                    .zone(Zone::Overlay)
                    .layer(mcx.layer)
                    .disabled(renaming)
                    .invalid(error.is_some())
                    .on_change(move |value, _, cx| {
                        change
                            .update(cx, |view, cx| {
                                if let Some(dialog) = view.rename.borrow_mut().as_mut() {
                                    dialog.value = value;
                                }
                                cx.notify();
                            })
                            .ok();
                    })
                    .on_submit(move |_, cx| {
                        submit
                            .update(cx, super::ProfileWorkspaceView::confirm_rename)
                            .ok();
                    })
                    .build(focus, window, cx);
                let field = Field::new(field_id, "New Name")
                    .status(FieldStatus {
                        error: error.map(SharedString::from),
                        dirty: false,
                    })
                    .child(field)
                    .into_any_element();
                let cancel_view = weak.clone();
                let cancel = dialogs::button(
                    mcx,
                    focus,
                    "cancel",
                    "Cancel",
                    ButtonVariant::Secondary,
                    !renaming,
                    move |_, cx| {
                        cancel_view
                            .update(cx, super::ProfileWorkspaceView::close_rename)
                            .ok();
                    },
                    window,
                    cx,
                );
                let confirm_view = weak.clone();
                let confirm = dialogs::button(
                    mcx,
                    focus,
                    CONFIRM,
                    if renaming { "Renaming..." } else { "Rename" },
                    ButtonVariant::Primary,
                    can_confirm,
                    move |_, cx| {
                        confirm_view
                            .update(cx, super::ProfileWorkspaceView::confirm_rename)
                            .ok();
                    },
                    window,
                    cx,
                );
                dialogs::frame(&theme, TITLE, vec![field], vec![cancel, confirm])
            },
            cx,
        );
        match modal {
            Some(id) => {
                if let Some(dialog) = self.rename.borrow_mut().as_mut() {
                    dialog.modal = Some(id);
                }
            }
            None => *self.rename.borrow_mut() = None,
        }
        cx.notify();
    }

    fn close_rename(&mut self, cx: &mut Context<Self>) {
        let modal = self
            .rename
            .borrow()
            .as_ref()
            .and_then(|dialog| dialog.modal);
        if let Some(id) = modal {
            self.overlays.close(id, cx);
        }
    }

    /// Enter in the field or the Rename button: writes pending edits, then
    /// renames.
    pub fn confirm_rename(&mut self, cx: &mut Context<Self>) {
        let (old, new) = {
            let mut dialog = self.rename.borrow_mut();
            let Some(dialog) = dialog.as_mut() else {
                return;
            };
            let RenameCheck::Ok(new) = dialog.check() else {
                return;
            };
            if dialog.renaming {
                return;
            }
            dialog.renaming = true;
            (dialog.original.clone(), new)
        };
        self.set_busy(Some(Busy::Renaming), cx);
        cx.notify();
        let weak = cx.weak_entity();
        self.editor.update(cx, |editor, cx| {
            editor.settle_then(cx, move |_, saved, cx| {
                cx.defer(move |cx| {
                    weak.update(cx, |view, cx| view.rename(old, new, saved, cx))
                        .ok();
                });
            });
        });
    }

    fn rename(&mut self, old: String, new: String, saved: bool, cx: &mut Context<Self>) {
        if !saved {
            self.refuse_rename(
                "Pending edits could not be saved. Retry or resolve them first.".to_owned(),
                cx,
            );
            return;
        }
        let rename = self.actions.rename(old.clone(), new.clone());
        call(
            cx,
            rename,
            move |view: &mut Self, result, cx| match result {
                Ok(had_launcher) => {
                    if let Some(dialog) = view.rename.borrow_mut().as_mut() {
                        dialog.renaming = false;
                    }
                    view.close_rename(cx);
                    *view.rename.borrow_mut() = None;
                    view.set_busy(None, cx);
                    let host_selects_profile = view.host_selects_profile;
                    // This workspace or its host opens the rename result;
                    // the autosave machine need not reload the bus echo.
                    view.echoes.expect(&old, &new);
                    view.editor.update(cx, |editor, cx| {
                        if !host_selects_profile {
                            editor.open(OpenTarget::Existing(new.clone()), cx);
                        }
                        // The reload disables the bar; focus returns to the
                        // opener once it is back.
                        editor.focus_when_ready(super::actions::action_id("rename").into(), cx);
                    });
                    let mut toast =
                        ToastSpec::success(format!("Renamed to ‘{}’", one_line(&new, 80)));
                    if had_launcher {
                        toast = toast
                            .body("Its exported launcher was removed. Export it again to use it.");
                    }
                    let weak = cx.weak_entity();
                    let (current, previous) = (new.clone(), old.clone());
                    view.overlays.toast_with_action(
                        toast,
                        UNDO_ACTION,
                        "Undo",
                        move |_, _, _, cx| {
                            weak.update(cx, |view, cx| view.undo_rename(current, previous, cx))
                                .ok();
                        },
                        cx,
                    );
                    cx.emit(WorkspaceEvent::Renamed { from: old, to: new });
                    cx.notify();
                }
                Err(error) => {
                    let message = match error.kind {
                        ServiceErrorKind::Conflict => name_taken(&new),
                        ServiceErrorKind::Validation { .. } => INVALID_NAME.to_owned(),
                        _ => one_line(&error.message, 200),
                    };
                    view.refuse_rename(message, cx);
                }
            },
        )
        .detach();
    }

    fn refuse_rename(&mut self, message: String, cx: &mut Context<Self>) {
        self.set_busy(None, cx);
        let shown = self
            .rename
            .borrow()
            .as_ref()
            .and_then(|dialog| dialog.modal);
        if shown.is_some_and(|id| self.overlays.is_open(id, cx)) {
            if let Some(dialog) = self.rename.borrow_mut().as_mut() {
                dialog.renaming = false;
                dialog.refused = Some((dialog.value.clone(), message));
            }
        } else {
            // The dialog was closed while the rename ran: say why here.
            *self.rename.borrow_mut() = None;
            self.toast_error(message, cx);
        }
        cx.notify();
    }

    /// The rename toast's Undo: renames back, without another toast.
    fn undo_rename(&mut self, current: String, previous: String, cx: &mut Context<Self>) {
        if self.busy.is_some() || self.leaving || self.rename.borrow().is_some() {
            self.toast_error(
                "Another profile action is running; Undo was not applied.".to_owned(),
                cx,
            );
            return;
        }
        self.set_busy(Some(Busy::Renaming), cx);
        cx.notify();
        let weak = cx.weak_entity();
        self.editor.update(cx, |editor, cx| {
            editor.settle_then(cx, move |_, saved, cx| {
                cx.defer(move |cx| {
                    weak.update(cx, |view, cx| view.run_undo(current, previous, saved, cx))
                        .ok();
                });
            });
        });
    }

    fn run_undo(&mut self, current: String, previous: String, saved: bool, cx: &mut Context<Self>) {
        if !saved {
            self.set_busy(None, cx);
            self.toast_error(
                "Pending edits could not be saved; the rename was kept.".to_owned(),
                cx,
            );
            cx.notify();
            return;
        }
        let rename = self.actions.rename(current.clone(), previous.clone());
        call(cx, rename, move |view: &mut Self, result, cx| {
            view.set_busy(None, cx);
            match result {
                Ok(_) => {
                    view.echoes.expect(&current, &previous);
                    if !view.host_selects_profile {
                        view.editor.update(cx, |editor, cx| {
                            editor.open(OpenTarget::Existing(previous.clone()), cx);
                        });
                    }
                    cx.emit(WorkspaceEvent::Renamed {
                        from: current,
                        to: previous,
                    });
                }
                Err(_) => view.toast_error(
                    format!("Could not rename ‘{}’ back.", one_line(&current, 80)),
                    cx,
                ),
            }
            cx.notify();
        })
        .detach();
    }
}
