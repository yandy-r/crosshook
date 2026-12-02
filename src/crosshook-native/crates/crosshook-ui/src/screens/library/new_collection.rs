//! New collection… from the card menu's Add to collection (Classic `CollectionEditModal` in
//! create mode, opened by `CollectionAssignMenu`): a name field checked as the user types
//! (empty, or a name another collection has), the store's refusal shown under the field, and on
//! success the game is added to the new collection. The modal returns focus to the card.

use std::cell::RefCell;
use std::rc::Rc;

use crosshook_view_model::library::collections::{
    check_new_collection_name, CollectionSummary, NewCollectionName,
};
use crosshook_widgets::focus::Zone;
use crosshook_widgets::form::{Field, FieldStatus, TextInput, TextInputState};
use crosshook_widgets::overlay::{DialogRole, DismissPolicy, ModalId, ModalSpec, ToastSpec};
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::ButtonVariant;
use crosshook_widgets::theme::Theme;
use gpui::{App, AppContext as _, Context, Entity, IntoElement as _, SharedString, Window};

use super::LibraryScreen;
use crate::bridge::call;
use crate::screens::profiles::dialogs;

/// Dialog title.
pub const TITLE: &str = "New Collection";
/// Focus suffix of the name field.
pub const NAME_FIELD: &str = "name";
/// Focus suffix of the Create button.
pub const CONFIRM: &str = "create";

/// The screen's one new-collection dialog: its input and, while open, its state.
pub(super) struct DialogSlot {
    input: Entity<TextInputState>,
    state: Rc<RefCell<Option<Dialog>>>,
}

impl DialogSlot {
    pub(super) fn new(window: &mut Window, cx: &mut Context<LibraryScreen>) -> Self {
        Self {
            input: cx.new(|cx| TextInputState::new(window, cx)),
            state: Rc::default(),
        }
    }
}

struct Dialog {
    modal: Option<ModalId>,
    /// The game the collection is created for.
    game: String,
    existing: Vec<CollectionSummary>,
    value: String,
    /// The store's refusal and the value it refused.
    refused: Option<(String, String)>,
    creating: bool,
}

impl Dialog {
    fn check(&self) -> NewCollectionName {
        check_new_collection_name(&self.value, &self.existing)
    }

    fn error(&self) -> Option<String> {
        match &self.refused {
            Some((value, message)) if *value == self.value => Some(message.clone()),
            _ => self.check().error(),
        }
    }
}

/// Opens the dialog for `game`, given the collections already in the store.
pub(super) fn open(
    screen: &Entity<LibraryScreen>,
    game: &str,
    existing: Vec<CollectionSummary>,
    _window: &mut Window,
    cx: &mut App,
) {
    let (state, input, overlays) = {
        let view = screen.read(cx);
        (
            view.new_collection.state.clone(),
            view.new_collection.input.clone(),
            view.overlays.clone(),
        )
    };
    if state.borrow().is_some() {
        // The dialog was closed while its create runs; the result will toast.
        overlays.toast(ToastSpec::info("A collection is still being created"), cx);
        return;
    }
    *state.borrow_mut() = Some(Dialog {
        modal: None,
        game: game.to_owned(),
        existing,
        value: String::new(),
        refused: None,
        creating: false,
    });
    let weak = screen.downgrade();
    let on_dismiss = state.clone();
    let content_state = state.clone();
    let spec = ModalSpec::new(TITLE)
        .role(DialogRole::Dialog)
        .dismiss(DismissPolicy::DIALOG)
        .initial_focus(NAME_FIELD)
        .on_dismiss(move |_, _, _, _| {
            // A create in flight finishes and adds the game; its result toasts.
            let idle = on_dismiss.borrow().as_ref().is_some_and(|d| !d.creating);
            if idle {
                *on_dismiss.borrow_mut() = None;
            }
        });
    let modal = overlays.open_modal(
        spec,
        move |mcx, focus, window, cx| {
            let theme = Theme::global(cx).clone();
            let (value, error, can_create, creating) = {
                let dialog = content_state.borrow();
                let Some(dialog) = dialog.as_ref() else {
                    return gpui::div().into_any_element();
                };
                let error = dialog.error();
                let can_create = error.is_none()
                    && matches!(dialog.check(), NewCollectionName::Ok(_))
                    && !dialog.creating;
                (dialog.value.clone(), error, can_create, dialog.creating)
            };
            let field_id = mcx.focus_id(NAME_FIELD).as_str().to_owned();
            let change = content_state.clone();
            let notify = weak.clone();
            let submit = weak.clone();
            let field = TextInput::new(field_id.clone(), &input, value)
                .label("Name")
                .zone(Zone::Overlay)
                .layer(mcx.layer)
                .disabled(creating)
                .invalid(error.is_some())
                .on_change(move |value, _, cx| {
                    if let Some(dialog) = change.borrow_mut().as_mut() {
                        dialog.value = value;
                    }
                    notify.update(cx, |_, cx| cx.notify()).ok();
                })
                .on_submit(move |_, cx| {
                    if let Some(screen) = submit.upgrade() {
                        confirm(&screen, cx);
                    }
                })
                .build(focus, window, cx);
            let field = Field::new(field_id, "Name")
                .status(FieldStatus {
                    error: error.map(SharedString::from),
                    dirty: false,
                })
                .child(field)
                .into_any_element();
            let cancel_screen = weak.clone();
            let cancel = dialogs::button(
                mcx,
                focus,
                "cancel",
                "Cancel",
                ButtonVariant::Secondary,
                !creating,
                move |_, cx| {
                    if let Some(screen) = cancel_screen.upgrade() {
                        close(&screen, cx);
                    }
                },
                window,
                cx,
            );
            let confirm_screen = weak.clone();
            let create = dialogs::button(
                mcx,
                focus,
                CONFIRM,
                if creating { "Creating..." } else { "Create" },
                ButtonVariant::Primary,
                can_create,
                move |_, cx| {
                    if let Some(screen) = confirm_screen.upgrade() {
                        confirm(&screen, cx);
                    }
                },
                window,
                cx,
            );
            dialogs::frame(&theme, TITLE, vec![field], vec![cancel, create])
        },
        cx,
    );
    match modal {
        Some(id) => {
            if let Some(dialog) = state.borrow_mut().as_mut() {
                dialog.modal = Some(id);
            }
        }
        None => *state.borrow_mut() = None,
    }
}

fn close(screen: &Entity<LibraryScreen>, cx: &mut App) {
    let view = screen.read(cx);
    let modal = view
        .new_collection
        .state
        .borrow()
        .as_ref()
        .and_then(|dialog| dialog.modal);
    let overlays = view.overlays.clone();
    if let Some(id) = modal {
        overlays.close(id, cx);
    }
}

/// Enter in the field or the Create button: creates the collection, then adds the game.
fn confirm(screen: &Entity<LibraryScreen>, cx: &mut App) {
    let (state, port) = {
        let view = screen.read(cx);
        (view.new_collection.state.clone(), view.collections.clone())
    };
    let Some(port) = port else {
        return;
    };
    let (name, game) = {
        let mut dialog = state.borrow_mut();
        let Some(dialog) = dialog.as_mut() else {
            return;
        };
        let NewCollectionName::Ok(name) = dialog.check() else {
            return;
        };
        if dialog.creating || dialog.error().is_some() {
            return;
        }
        dialog.creating = true;
        (name, dialog.game.clone())
    };
    let create = port.create(name.clone());
    screen.update(cx, |_, cx| {
        cx.notify();
        call(cx, create, move |view: &mut LibraryScreen, result, cx| {
            let state = view.new_collection.state.clone();
            let shown = state
                .borrow()
                .as_ref()
                .and_then(|dialog| dialog.modal)
                .is_some_and(|id| view.overlays.is_open(id, cx));
            match result {
                Ok(id) => {
                    if let Some(modal) = state.borrow_mut().take().and_then(|d| d.modal) {
                        view.overlays.close(modal, cx);
                    }
                    let screen = cx.entity();
                    cx.defer(move |cx| {
                        super::collections::set_member(&screen, &game, id, &name, true, true, cx);
                    });
                }
                Err(error) if shown => {
                    if let Some(dialog) = state.borrow_mut().as_mut() {
                        dialog.creating = false;
                        dialog.refused =
                            Some((dialog.value.clone(), one_line(&error.message, 200)));
                    }
                }
                Err(error) => {
                    // The dialog was closed while the create ran: say why here.
                    *state.borrow_mut() = None;
                    super::collections::toast_failure(
                        view,
                        "Collection not created",
                        &error.message,
                        cx,
                    );
                }
            }
            cx.notify();
        })
        .detach();
    });
}
