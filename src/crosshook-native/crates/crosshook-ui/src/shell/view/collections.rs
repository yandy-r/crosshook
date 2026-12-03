//! Sidebar Collections (YAN-800 PR1): the list, New Collection, and the
//! create/edit dialog (rename, description, delete) over the bridge's
//! [`CollectionsPort`]. Clicking a row opens its edit dialog; the full view
//! modal arrives in PR2. Data loads once at startup and after each mutation
//! the shell itself makes — no polling.

use std::cell::RefCell;
use std::rc::Rc;

use crosshook_view_model::library::collections::{
    check_collection_name, normalized_description, CollectionRow, CollectionSummary,
    NewCollectionName,
};
use crosshook_widgets::focus::{A11y, Focusable, Role, Zone};
use crosshook_widgets::form::{Field, FieldStatus, TextInput, TextInputState};
use crosshook_widgets::overlay::{DialogRole, DismissPolicy, ModalId, ModalSpec, ToastSpec};
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::ButtonVariant;
use crosshook_widgets::theme::Theme;
use gpui::{App, AppContext as _, Context, Entity, IntoElement as _, SharedString, Window};

use super::Shell;
use crate::bridge::call;
use crate::screens::profiles::dialogs;

/// Focus id of the New Collection sidebar button.
pub const NEW_ID: &str = "nav.collections.new";
/// Focus id prefix of a collection row (`nav.collection.<id>`).
pub const ROW_PREFIX: &str = "nav.collection.";

/// The shell's collections state: rows plus the one open dialog, if any.
pub struct State {
    pub rows: Vec<CollectionRow>,
    pub loaded: bool,
    pub error: Option<String>,
    name_input: Entity<TextInputState>,
    desc_input: Entity<TextInputState>,
    dialog: Rc<RefCell<Option<Dialog>>>,
}

struct Dialog {
    modal: Option<ModalId>,
    /// `None` creates; `Some(id)` edits that collection.
    editing: Option<String>,
    name: String,
    description: String,
    refused: Option<(String, String)>,
    busy: bool,
    confirm_delete: bool,
}

impl Dialog {
    fn check(&self, rows: &[CollectionRow]) -> NewCollectionName {
        let existing: Vec<CollectionSummary> = rows
            .iter()
            .map(|row| CollectionSummary {
                id: row.id.clone(),
                name: row.name.clone(),
            })
            .collect();
        check_collection_name(&self.name, &existing, self.editing.as_deref())
    }

    fn error(&self, rows: &[CollectionRow]) -> Option<String> {
        match &self.refused {
            Some((value, message)) if *value == self.name => Some(message.clone()),
            _ => self.check(rows).error(),
        }
    }
}

impl State {
    pub fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        Self {
            rows: Vec::new(),
            loaded: false,
            error: None,
            name_input: cx.new(|cx| TextInputState::new(window, cx)),
            desc_input: cx.new(|cx| TextInputState::new(window, cx)),
            dialog: Rc::default(),
        }
    }
}

impl Shell {
    /// Sidebar collection entries built this frame (rows + New button).
    pub fn collections_count(&self) -> usize {
        if self.collections_available() {
            self.collections.rows.len() + 1
        } else {
            0
        }
    }

    /// Empty/degraded note under the Collections heading, if any.
    pub fn collections_empty_text(&self) -> Option<&str> {
        if !self.collections_available() {
            Some("Collections unavailable")
        } else if let Some(error) = &self.collections.error {
            Some(error.as_str())
        } else if self.collections.loaded && self.collections.rows.is_empty() {
            Some("No collections yet. Create one or import a preset to group your profiles.")
        } else {
            None
        }
    }

    /// Sidebar collection rows (tests).
    pub fn collection_rows(&self) -> &[CollectionRow] {
        &self.collections.rows
    }

    /// The collections port, when the host gave one and the store is up.
    pub fn collections_available(&self) -> bool {
        self.host
            .collections
            .as_ref()
            .is_some_and(|port| port.available())
    }

    /// (Re)loads the sidebar list. Event-driven: startup and own mutations.
    pub fn reload_collections(&mut self, cx: &mut Context<Self>) {
        let Some(port) = self.host.collections.clone() else {
            self.collections.loaded = true;
            return;
        };
        if !port.available() {
            self.collections.loaded = true;
            return;
        }
        let read = port.list();
        call(cx, read, |shell: &mut Shell, result, cx| {
            shell.collections.loaded = true;
            match result {
                Ok(rows) => {
                    shell.collections.rows = rows;
                    shell.collections.error = None;
                }
                Err(error) => {
                    shell.collections.error = Some(one_line(&error.message, 200));
                }
            }
            cx.notify();
        })
        .detach();
    }

    /// Opens the create dialog.
    pub fn open_new_collection(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.open_collection_dialog(None, cx);
    }

    /// Opens the edit dialog for `id` (rename, description, delete).
    pub fn open_collection(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(row) = self.collections.rows.iter().find(|row| row.id == id) else {
            return;
        };
        let editing = row.id.clone();
        let name = row.name.clone();
        let description = row.description.clone().unwrap_or_default();
        self.open_collection_dialog_with(Some(editing), name, description, cx);
    }

    fn open_collection_dialog(&mut self, editing: Option<String>, cx: &mut Context<Self>) {
        let (name, description) = match &editing {
            Some(id) => match self.collections.rows.iter().find(|row| &row.id == id) {
                Some(row) => (
                    row.name.clone(),
                    row.description.clone().unwrap_or_default(),
                ),
                None => return,
            },
            None => (String::new(), String::new()),
        };
        self.open_collection_dialog_with(editing, name, description, cx);
    }

    fn open_collection_dialog_with(
        &mut self,
        editing: Option<String>,
        name: String,
        description: String,
        cx: &mut Context<Self>,
    ) {
        if self.collections.dialog.borrow().is_some() {
            return;
        }
        let title = if editing.is_some() {
            "Edit collection"
        } else {
            "New Collection"
        };
        *self.collections.dialog.borrow_mut() = Some(Dialog {
            modal: None,
            editing,
            name,
            description,
            refused: None,
            busy: false,
            confirm_delete: false,
        });
        let state = self.collections.dialog.clone();
        let name_input = self.collections.name_input.clone();
        let desc_input = self.collections.desc_input.clone();
        let rows = self.collections.rows.clone();
        let weak = cx.weak_entity();
        let dismiss_state = state.clone();
        let request_state = state.clone();
        let request_weak = weak.clone();
        let spec = ModalSpec::new(title)
            .role(DialogRole::Dialog)
            .dismiss(DismissPolicy::DIALOG)
            .initial_focus("name")
            .on_dismiss_request(move |_, _, cx| {
                // A write is in flight: keep the dialog (and its failure
                // surface) until it settles.
                if request_state
                    .borrow()
                    .as_ref()
                    .is_some_and(|dialog| dialog.busy)
                {
                    return;
                }
                request_weak
                    .update(cx, super::Shell::close_collection_dialog)
                    .ok();
            })
            .on_dismiss(move |_, _, _, _| {
                let idle = dismiss_state
                    .borrow()
                    .as_ref()
                    .is_some_and(|dialog| !dialog.busy);
                if idle {
                    *dismiss_state.borrow_mut() = None;
                }
            });
        let modal = self.overlays.open_modal(
            spec,
            move |mcx, focus, window, cx| {
                let theme = Theme::global(cx).clone();
                let Some(snapshot) = state.borrow().as_ref().map(|dialog| {
                    (
                        dialog.editing.is_some(),
                        dialog.error(&rows),
                        matches!(dialog.check(&rows), NewCollectionName::Ok(_))
                            && dialog.error(&rows).is_none()
                            && !dialog.busy,
                        dialog.busy,
                        dialog.confirm_delete,
                        dialog.name.clone(),
                        dialog.description.clone(),
                    )
                }) else {
                    return gpui::div().into_any_element();
                };
                let (is_edit, error, can_save, busy, confirm_delete, name, description) = snapshot;
                let mut field =
                    |focus: &mut crosshook_widgets::focus::FocusLayer,
                     suffix: &'static str,
                     label: &'static str,
                     input: &Entity<TextInputState>,
                     value: String,
                     invalid: bool,
                     state: &Rc<RefCell<Option<Dialog>>>| {
                        let field_id = mcx.focus_id(suffix).as_str().to_owned();
                        let change = state.clone();
                        let notify = weak.clone();
                        let submit = weak.clone();
                        let is_name = suffix == "name";
                        let widget = TextInput::new(field_id.clone(), input, value)
                            .label(label)
                            .zone(Zone::Overlay)
                            .layer(mcx.layer)
                            .disabled(busy)
                            .invalid(invalid)
                            .on_submit(move |_, cx| {
                                if is_name {
                                    submit
                                        .update(cx, |shell, cx| {
                                            shell.confirm_collection_dialog(cx);
                                        })
                                        .ok();
                                }
                            })
                            .on_change(move |value, _, cx| {
                                if let Some(dialog) = change.borrow_mut().as_mut() {
                                    if suffix == "name" {
                                        dialog.name = value;
                                    } else {
                                        dialog.description = value;
                                    }
                                }
                                notify.update(cx, |_, cx| cx.notify()).ok();
                            })
                            .build(focus, window, cx);
                        Field::new(field_id, label)
                            .status(FieldStatus {
                                error: if suffix == "name" {
                                    error.clone().map(SharedString::from)
                                } else {
                                    None
                                },
                                dirty: false,
                            })
                            .child(widget)
                            .into_any_element()
                    };
                let name_field = field(
                    focus,
                    "name",
                    "Name",
                    &name_input,
                    name,
                    error.is_some(),
                    &state,
                );
                let desc_field = field(
                    focus,
                    "description",
                    "Description (optional)",
                    &desc_input,
                    description,
                    false,
                    &state,
                );
                let cancel_shell = weak.clone();
                let cancel = dialogs::button(
                    mcx,
                    focus,
                    "cancel",
                    "Cancel",
                    ButtonVariant::Secondary,
                    !busy,
                    move |_, cx| {
                        cancel_shell
                            .update(cx, super::Shell::close_collection_dialog)
                            .ok();
                    },
                    window,
                    cx,
                );
                let save_shell = weak.clone();
                let save = dialogs::button(
                    mcx,
                    focus,
                    "save",
                    if busy {
                        "Saving..."
                    } else if is_edit {
                        "Save"
                    } else {
                        "Create"
                    },
                    ButtonVariant::Primary,
                    can_save,
                    move |_, cx| {
                        save_shell
                            .update(cx, super::Shell::confirm_collection_dialog)
                            .ok();
                    },
                    window,
                    cx,
                );
                let mut buttons = vec![cancel, save];
                if is_edit {
                    let delete_shell = weak.clone();
                    let delete = dialogs::button(
                        mcx,
                        focus,
                        "delete",
                        if confirm_delete {
                            "Confirm delete"
                        } else {
                            "Delete collection"
                        },
                        ButtonVariant::Secondary,
                        !busy,
                        move |_, cx| {
                            delete_shell
                                .update(cx, super::Shell::delete_collection_dialog)
                                .ok();
                        },
                        window,
                        cx,
                    );
                    buttons.insert(0, delete);
                }
                dialogs::frame(&theme, title, vec![name_field, desc_field], buttons)
            },
            cx,
        );
        match modal {
            Some(id) => {
                if let Some(dialog) = self.collections.dialog.borrow_mut().as_mut() {
                    dialog.modal = Some(id);
                }
            }
            None => *self.collections.dialog.borrow_mut() = None,
        }
        cx.notify();
    }

    fn close_collection_dialog(&mut self, cx: &mut Context<Self>) {
        let modal = self
            .collections
            .dialog
            .borrow_mut()
            .take()
            .and_then(|dialog| dialog.modal);
        if let Some(id) = modal {
            self.overlays.close(id, cx);
        }
        cx.notify();
    }

    /// Create or save: create (+description), or rename then description.
    /// A description failure after a successful name write raises the
    /// description-retry toast (Classic `AppShell`), as a typed toast action.
    fn confirm_collection_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(port) = self.host.collections.clone() else {
            return;
        };
        let (editing, name, description) = {
            let mut dialog = self.collections.dialog.borrow_mut();
            let Some(dialog) = dialog.as_mut() else {
                return;
            };
            let NewCollectionName::Ok(name) = dialog.check(&self.collections.rows) else {
                return;
            };
            if dialog.busy || dialog.error(&self.collections.rows).is_some() {
                return;
            }
            dialog.busy = true;
            (
                dialog.editing.clone(),
                name,
                normalized_description(&dialog.description),
            )
        };
        cx.notify();
        match editing {
            None => {
                let create = port.create(name.clone());
                call(
                    cx,
                    create,
                    move |shell: &mut Shell, result, cx| match result {
                        Ok(id) => shell.finish_create(id, description, cx),
                        Err(error) => shell.collection_dialog_failed(&error.message, cx),
                    },
                )
                .detach();
            }
            Some(id) => {
                let rename = port.rename(id.clone(), name);
                call(
                    cx,
                    rename,
                    move |shell: &mut Shell, result, cx| match result {
                        Ok(()) => shell.finish_rename(id, description, cx),
                        Err(error) => shell.collection_dialog_failed(&error.message, cx),
                    },
                )
                .detach();
            }
        }
    }

    fn finish_create(&mut self, id: String, description: Option<String>, cx: &mut Context<Self>) {
        self.close_collection_dialog(cx);
        self.reload_collections(cx);
        let Some(description) = description else {
            return;
        };
        let Some(port) = self.host.collections.clone() else {
            return;
        };
        let write = port.set_description(id.clone(), Some(description.clone()));
        call(cx, write, move |shell: &mut Shell, result, cx| {
            if result.is_err() {
                shell.description_retry_toast(id.clone(), Some(description.clone()), cx);
            }
            shell.reload_collections(cx);
        })
        .detach();
    }

    fn finish_rename(&mut self, id: String, description: Option<String>, cx: &mut Context<Self>) {
        let Some(port) = self.host.collections.clone() else {
            self.close_collection_dialog(cx);
            return;
        };
        let write = port.set_description(id.clone(), description.clone());
        call(cx, write, move |shell: &mut Shell, result, cx| {
            shell.close_collection_dialog(cx);
            if result.is_err() {
                shell.description_retry_toast(id.clone(), description.clone(), cx);
            }
            shell.reload_collections(cx);
        })
        .detach();
    }

    fn collection_dialog_failed(&mut self, message: &str, cx: &mut Context<Self>) {
        if let Some(dialog) = self.collections.dialog.borrow_mut().as_mut() {
            dialog.busy = false;
            dialog.refused = Some((dialog.name.clone(), one_line(message, 200)));
        }
        cx.notify();
    }

    /// First press arms the confirm; second deletes and closes.
    fn delete_collection_dialog(&mut self, cx: &mut Context<Self>) {
        let armed = {
            let mut dialog = self.collections.dialog.borrow_mut();
            let Some(dialog) = dialog.as_mut() else {
                return;
            };
            if !dialog.confirm_delete {
                dialog.confirm_delete = true;
                false
            } else {
                dialog.busy = true;
                true
            }
        };
        cx.notify();
        if !armed {
            return;
        }
        let (Some(port), Some(id)) = (
            self.host.collections.clone(),
            self.collections
                .dialog
                .borrow()
                .as_ref()
                .and_then(|dialog| dialog.editing.clone()),
        ) else {
            return;
        };
        let delete = port.delete(id);
        call(cx, delete, |shell: &mut Shell, result, cx| match result {
            Ok(()) => {
                shell.close_collection_dialog(cx);
                shell.reload_collections(cx);
            }
            Err(error) => shell.collection_dialog_failed(&error.message, cx),
        })
        .detach();
    }

    /// Classic's description-retry toast: name saved, description not.
    fn description_retry_toast(
        &mut self,
        id: String,
        description: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let weak = cx.weak_entity();
        let port = self.host.collections.clone();
        self.overlays.toast_with_action(
            ToastSpec::warning("Name saved, but the description could not be saved.")
                .body("Retry saves the description again."),
            "collections.retry-description",
            "Retry",
            move |_, _, _, cx| {
                let (Some(port), Some(shell)) = (port.clone(), weak.upgrade()) else {
                    return;
                };
                let write = port.set_description(id.clone(), description.clone());
                let (id, description) = (id.clone(), description.clone());
                shell.update(cx, |_, cx| {
                    call(cx, write, move |shell: &mut Shell, result, cx| {
                        match result {
                            Ok(()) => {
                                shell
                                    .overlays
                                    .toast(ToastSpec::success("Description saved"), cx);
                            }
                            // The toast closed when Retry ran: raise it again so the
                            // unsaved description stays retryable.
                            Err(_) => shell.description_retry_toast(id, description, cx),
                        }
                        shell.reload_collections(cx);
                    })
                    .detach();
                });
            },
            cx,
        );
    }
}

/// Sidebar rows for the collections, plus the New Collection button.
pub fn sidebar_items(
    shell: &Shell,
    theme: &Theme,
    variant: crate::shell::layout::SidebarVariant,
    cx: &App,
) -> Vec<Focusable> {
    let mut items: Vec<Focusable> = Vec::new();
    if !shell.collections_available() {
        return items;
    }
    for row in &shell.collections.rows {
        let me = shell.me.clone();
        let id = row.id.clone();
        let label = format!("{} ({} profiles)", row.name, row.profile_count);
        let face = super::chrome::collection_row(theme, variant, row);
        items.push(
            Focusable::new(
                format!("{ROW_PREFIX}{}", row.id),
                Zone::Sidebar,
                A11y::new(Role::Button, label),
                face,
            )
            .on_activate(move |_, cx| {
                me.update(cx, |shell, cx| shell.open_collection(&id, cx))
                    .ok();
            }),
        );
        let _ = cx;
    }
    let me = shell.me.clone();
    items.push(
        Focusable::new(
            NEW_ID,
            Zone::Sidebar,
            A11y::new(Role::Button, "New Collection"),
            super::chrome::collection_new_row(theme, variant),
        )
        .on_activate(move |window, cx| {
            me.update(cx, |shell, cx| shell.open_new_collection(window, cx))
                .ok();
        }),
    );
    items
}
