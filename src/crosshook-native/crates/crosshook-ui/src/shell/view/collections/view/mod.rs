//! The collection view modal (Classic `CollectionViewModal.tsx`): the count
//! line, Edit (the edit dialog, stacked on top), a member search, each member
//! with Open / Launch / Edit (the Library card's own destinations in Hero
//! Detail), a two-step Delete collection and Done.
//!
//! The modal's draw closure only reads [`ViewModal`], which the shell keeps
//! current: the shell entity is being drawn while the overlay draws.

use crosshook_view_model::library::collection_view::{
    count_line, empty_text, filter_members, CollectionMember,
};
use crosshook_view_model::library::collections::CollectionRow;
use crosshook_widgets::a11y::Region;
use crosshook_widgets::focus::{A11y, Role, Zone};
use crosshook_widgets::form::{Field, TextInput};
use crosshook_widgets::overlay::{ConfirmSpec, DialogRole, DismissPolicy, ModalId, ModalSpec};
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{self, ButtonVariant, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, AnyElement, Context, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Styled as _,
};

mod defaults;
mod defaults_render;
mod export;
mod members;

use super::super::super::Shell;
use crate::bridge::call;
use crate::screens::profiles::dialogs;
use members::member_row;

/// Width of the view modal, wider than a form dialog for the member rows.
const VIEW_WIDTH: f32 = 640.0;

/// What the open view modal shows.
pub(super) struct ViewModal {
    modal: Option<ModalId>,
    row: CollectionRow,
    /// The member names last read; `None` while the first read runs.
    member_names: Option<Vec<String>>,
    /// `member_names` joined with the Library, as listed.
    members: Option<Vec<CollectionMember>>,
    /// Why the last member read failed; cleared by a successful read.
    members_error: Option<String>,
    query: String,
    /// An export is between its chooser and its write.
    exporting: bool,
    defaults: defaults::DefaultsEditor,
    busy: bool,
    error: Option<String>,
}

impl Shell {
    /// Opens the view modal for collection `id`.
    pub(super) fn open_collection_view(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.collections.view.borrow().is_some() {
            return;
        }
        let Some(row) = self
            .collections
            .rows
            .iter()
            .find(|row| row.id == id)
            .cloned()
        else {
            return;
        };
        let title = one_line(&row.name, 120);
        *self.collections.view.borrow_mut() = Some(ViewModal {
            modal: None,
            row,
            member_names: None,
            members: None,
            members_error: None,
            query: String::new(),
            exporting: false,
            defaults: defaults::DefaultsEditor::default(),
            busy: false,
            error: None,
        });
        let state = self.collections.view.clone();
        let request_state = state.clone();
        let dismiss_state = state.clone();
        let search_input = self.collections.search_input.clone();
        let env_inputs = self.collections.env_inputs.clone();
        let can_export = self
            .host
            .collections
            .as_ref()
            .is_some_and(|port| port.dialogs().is_some());
        env_inputs.borrow_mut().clear();
        let weak = cx.weak_entity();
        let request_weak = weak.clone();
        let spec = ModalSpec::new(title)
            .role(DialogRole::Dialog)
            .dismiss(DismissPolicy::DIALOG)
            .width(VIEW_WIDTH)
            .initial_focus("edit")
            .on_dismiss_request(move |_, _, cx| {
                // A delete or defaults save is in flight: keep the modal until it settles.
                if request_state
                    .borrow()
                    .as_ref()
                    .is_some_and(|view| view.busy || view.exporting || view.defaults.saving)
                {
                    return;
                }
                request_weak
                    .update(cx, Shell::request_close_collection_view)
                    .ok();
            })
            .on_dismiss(move |_, _, _, _| {
                let idle = dismiss_state
                    .borrow()
                    .as_ref()
                    .is_some_and(|view| !view.busy && !view.exporting && !view.defaults.saving);
                if idle {
                    *dismiss_state.borrow_mut() = None;
                }
            });
        let modal = self.overlays.open_modal(
            spec,
            move |mcx, focus, window, cx| {
                let theme = Theme::global(cx).clone();
                let Some(snapshot) = state.borrow().as_ref().map(|view| {
                    let shown = view
                        .members
                        .as_ref()
                        .map(|members| filter_members(members, &view.query));
                    (
                        view.row.clone(),
                        view.members.as_ref().map(Vec::len),
                        shown,
                        view.query.clone(),
                        view.busy || view.exporting || view.defaults.saving,
                        view.error.clone(),
                        view.members_error.clone(),
                    )
                }) else {
                    return div().into_any_element();
                };
                let (row, total, shown, query, busy, error, members_error) = snapshot;
                let action =
                    |suffix: &str,
                     label: &str,
                     spoken: String,
                     variant: ButtonVariant,
                     enabled: bool,
                     run: Box<dyn Fn(&mut Shell, &mut gpui::Window, &mut Context<Shell>)>,
                     focus: &mut crosshook_widgets::focus::FocusLayer,
                     window: &mut gpui::Window,
                     cx: &mut gpui::App| {
                        let weak = weak.clone();
                        dialogs::button_described(
                            mcx,
                            focus,
                            suffix,
                            label,
                            A11y::new(Role::Button, spoken),
                            variant,
                            enabled,
                            move |window, cx| {
                                weak.update(cx, |shell, cx| run(shell, window, cx)).ok();
                            },
                            window,
                            cx,
                        )
                    };

                let mut body: Vec<AnyElement> = Vec::new();
                body.push(dialogs::paragraph(
                    &theme,
                    one_line(
                        &count_line(row.profile_count, row.description.as_deref()),
                        300,
                    ),
                ));
                let id = row.id.clone();
                body.push(
                    div()
                        .flex()
                        .flex_row()
                        .gap(theme.spacing(8.0))
                        .child(action(
                            "edit",
                            "Edit",
                            "Edit collection".to_owned(),
                            ButtonVariant::Secondary,
                            !busy,
                            Box::new(move |shell, _, cx| {
                                shell.open_collection_dialog(Some(id.clone()), cx);
                            }),
                            focus,
                            window,
                            cx,
                        ))
                        .child(action(
                            "close",
                            "Close",
                            "Close".to_owned(),
                            ButtonVariant::Secondary,
                            !busy,
                            Box::new(|shell, _, cx| shell.request_close_collection_view(cx)),
                            focus,
                            window,
                            cx,
                        ))
                        .into_any_element(),
                );
                let editor = state.borrow().as_ref().map(|view| view.defaults.clone());
                if let Some(editor) = editor {
                    let dcx = defaults_render::DefaultsCx {
                        mcx,
                        theme: &theme,
                        shell: weak.clone(),
                        env_inputs: &env_inputs,
                        busy,
                    };
                    body.extend(defaults_render::defaults_section(
                        &dcx, &editor, focus, window, cx,
                    ));
                }
                let search_state = state.clone();
                let search_weak = weak.clone();
                let search_id = mcx.focus_id("search").as_str().to_owned();
                let search = TextInput::new(search_id.clone(), &search_input, query)
                    .label("Search this collection")
                    .zone(Zone::Overlay)
                    .layer(mcx.layer)
                    .on_change(move |value, _, cx| {
                        if let Some(view) = search_state.borrow_mut().as_mut() {
                            view.query = value;
                        }
                        search_weak.update(cx, |_, cx| cx.notify()).ok();
                    })
                    .build(focus, window, cx);
                body.push(
                    Field::new(search_id, "Search this collection")
                        .child(search)
                        .into_any_element(),
                );
                match (total, shown) {
                    (Some(total), Some(shown)) => match empty_text(total, shown.len()) {
                        // A failed read shows its error alone, not "no profiles yet".
                        Some(_) if total == 0 && members_error.is_some() => {}
                        Some(text) => body.push(dialogs::paragraph(&theme, text)),
                        None => {
                            for (index, member) in shown.iter().enumerate() {
                                body.push(member_row(&theme, member, |suffix, label, tab| {
                                    let name = member.name.clone();
                                    action(
                                        &format!("member.{index}.{suffix}"),
                                        label,
                                        format!("{label} {}", one_line(&member.name, 120)),
                                        ButtonVariant::Secondary,
                                        !busy,
                                        Box::new(move |shell, window, cx| {
                                            shell.open_member(&name, tab, window, cx);
                                        }),
                                        focus,
                                        window,
                                        cx,
                                    )
                                }));
                            }
                        }
                    },
                    _ => body.push(dialogs::paragraph(&theme, "Loading members…")),
                }
                for (index, error) in [members_error, error].into_iter().flatten().enumerate() {
                    let error = one_line(&error, 200);
                    let id = format!("collections.view.error.{index}");
                    body.push(
                        Region::Alert
                            .named(
                                styles::text(&theme, TextRole::Body)
                                    .apply(
                                        div()
                                            .id(id)
                                            .debug_selector(|| "collections.view.error".into()),
                                    )
                                    .text_color(theme.color(ColorToken::Danger))
                                    .child(error.clone()),
                                error,
                                cx,
                            )
                            .into_any_element(),
                    );
                }

                let mut buttons = Vec::new();
                if can_export {
                    buttons.push(action(
                        "export",
                        "Export Preset",
                        "Export collection preset".to_owned(),
                        ButtonVariant::Ghost,
                        !busy,
                        Box::new(|shell, _, cx| shell.export_collection_view(cx)),
                        focus,
                        window,
                        cx,
                    ));
                }
                buttons.push(action(
                    "delete",
                    "Delete collection",
                    "Delete collection".to_owned(),
                    ButtonVariant::Danger,
                    !busy,
                    Box::new(|shell, _, cx| shell.ask_delete_from_collection_view(cx)),
                    focus,
                    window,
                    cx,
                ));
                buttons.push(action(
                    "done",
                    "Done",
                    "Done".to_owned(),
                    ButtonVariant::Primary,
                    !busy,
                    Box::new(|shell, _, cx| shell.request_close_collection_view(cx)),
                    focus,
                    window,
                    cx,
                ));
                dialogs::frame(&theme, &one_line(&row.name, 120), body, buttons)
            },
            cx,
        );
        match modal {
            Some(id) => {
                if let Some(view) = self.collections.view.borrow_mut().as_mut() {
                    view.modal = Some(id);
                }
                self.reload_collection_members(cx);
                self.reload_collection_defaults(cx);
            }
            None => *self.collections.view.borrow_mut() = None,
        }
        cx.notify();
    }

    /// The user's Close / Done / Escape: refused while a delete or a defaults save (and its
    /// re-read) is in flight, so its result still has a modal to land in.
    pub(super) fn request_close_collection_view(&mut self, cx: &mut Context<Self>) {
        if self.collection_view_busy() {
            return;
        }
        self.close_collection_view(cx);
    }

    /// [`Self::collection_view_busy`] for tests.
    #[cfg(any(test, feature = "test-support"))]
    pub fn collection_view_busy_for_test(&self) -> bool {
        self.collection_view_busy()
    }

    /// Whether the open view has a delete or a defaults save in flight.
    pub(super) fn collection_view_busy(&self) -> bool {
        self.collections
            .view
            .borrow()
            .as_ref()
            .is_some_and(|view| view.busy || view.exporting || view.defaults.saving)
    }

    /// Closes the view modal (and anything stacked on it).
    pub(super) fn close_collection_view(&mut self, cx: &mut Context<Self>) {
        let modal = self
            .collections
            .view
            .borrow_mut()
            .take()
            .and_then(|view| view.modal);
        if let Some(id) = modal {
            self.overlays.close(id, cx);
        }
        cx.notify();
    }

    /// After the sidebar rows reload: follow a rename, refetch the members,
    /// or close when the collection is gone.
    pub(super) fn sync_collection_view(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self
            .collections
            .view
            .borrow()
            .as_ref()
            .map(|view| view.row.id.clone())
        else {
            return;
        };
        match self
            .collections
            .rows
            .iter()
            .find(|row| row.id == id)
            .cloned()
        {
            Some(row) => {
                if let Some(view) = self.collections.view.borrow_mut().as_mut() {
                    view.row = row;
                }
                self.reload_collection_members(cx);
            }
            None => self.close_collection_view(cx),
        }
    }

    /// Delete collection asks in a destructive confirm stacked on the view (dialog map); only
    /// Confirm deletes.
    fn ask_delete_from_collection_view(&mut self, cx: &mut Context<Self>) {
        let name = {
            let view = self.collections.view.borrow();
            let Some(view) = view.as_ref() else {
                return;
            };
            if view.busy {
                return;
            }
            one_line(&view.row.name, 120)
        };
        let spec = ConfirmSpec::destructive(
            &format!("Delete {name}?"),
            "The collection, its memberships and its launch defaults are removed. Its profiles stay.",
            "Delete collection",
        );
        let weak = cx.weak_entity();
        let opened = self
            .overlays
            .confirm_then(spec, cx, move |confirmed, _, cx| {
                if confirmed {
                    weak.update(cx, Shell::delete_from_collection_view).ok();
                }
            });
        if opened.is_none() {
            tracing::warn!("the delete confirmation did not open: the overlay stack is full");
        }
    }

    /// Deletes the open collection, then closes the view.
    fn delete_from_collection_view(&mut self, cx: &mut Context<Self>) {
        let id = {
            let mut view = self.collections.view.borrow_mut();
            let Some(view) = view.as_mut() else {
                return;
            };
            if view.busy {
                return;
            }
            view.busy = true;
            view.error = None;
            view.row.id.clone()
        };
        cx.notify();
        let Some(port) = self.host.collections.clone() else {
            return;
        };
        let delete = port.delete(id);
        call(cx, delete, |shell: &mut Shell, result, cx| {
            match result {
                Ok(()) => {
                    if let Some(view) = shell.collections.view.borrow_mut().as_mut() {
                        view.busy = false;
                    }
                    shell.close_collection_view(cx);
                    shell.reload_collections(cx);
                }
                Err(error) => {
                    if let Some(view) = shell.collections.view.borrow_mut().as_mut() {
                        view.busy = false;
                        view.error = Some(one_line(&error.message, 200));
                    }
                }
            }
            cx.notify();
        })
        .detach();
    }
}
