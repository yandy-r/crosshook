//! The actions bar (Classic `HeroProfileActionsBar`: Duplicate, Rename,
//! Delete) and the duplicate, delete and new-profile review flows.

use crosshook_view_model::profile::editor::OpenTarget;
use std::rc::Rc;

use crosshook_widgets::focus::{A11y, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::overlay::{ConfirmSpec, ToastSpec};
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, Tone};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, Context, InteractiveElement as _,
    IntoElement, ParentElement as _, StatefulInteractiveElement as _, Styled as _, WeakEntity,
    Window,
};

use super::rules::{delete_body, delete_label, next_after_delete};
use super::{Busy, ProfileWorkspaceView, WorkspaceEvent, ID_PREFIX, UNSAVED};
use crate::bridge::call;
use crate::screens::profiles::editor::{SaveReviewRequest, Toolbar};
use crate::screens::profiles::review::{self, ReviewSpec};

/// Focus id of an actions bar button (`duplicate`, `rename`, `delete`).
pub fn action_id(action: &str) -> String {
    format!("{ID_PREFIX}.{action}")
}

fn name_of(name: &str) -> String {
    one_line(name, 80)
}

impl ProfileWorkspaceView {
    /// The actions bar, drawn by the editor in its focus layer.
    pub(super) fn toolbar(&self, cx: &mut Context<Self>) -> Toolbar {
        let weak = cx.weak_entity();
        Rc::new(move |actionable, focus, window, cx| {
            let (busy, exchanging, history) = weak.upgrade().map_or((None, false, false), |view| {
                let view = view.read(cx);
                let exchanging = view.exchange().is_some_and(|m| m.busy().is_some());
                (view.busy, exchanging, view.history.is_some())
            });
            let enabled = actionable && busy.is_none() && !exchanging;
            actions_bar(&weak, enabled, busy, history, focus, window, cx)
        })
    }

    /// Duplicates the open profile (after writing pending edits) and opens
    /// the copy, named by the store: `"<name> (Copy)"`, `"<name> (Copy 2)"`…
    pub fn request_duplicate(&mut self, cx: &mut Context<Self>) {
        let Some(name) = self.actionable(cx) else {
            return;
        };
        self.set_busy(Some(Busy::Duplicating), cx);
        cx.notify();
        let weak = cx.weak_entity();
        self.editor.update(cx, |editor, cx| {
            editor.settle_then(cx, move |_, saved, cx| {
                cx.defer(move |cx| {
                    weak.update(cx, |view, cx| view.duplicate(name, saved, cx))
                        .ok();
                });
            });
        });
    }

    fn duplicate(&mut self, name: String, saved: bool, cx: &mut Context<Self>) {
        if !saved {
            self.set_busy(None, cx);
            self.toast_error(UNSAVED.to_owned(), cx);
            cx.notify();
            return;
        }
        call(
            cx,
            self.actions.duplicate(name.clone()),
            move |view: &mut Self, result, cx| {
                view.set_busy(None, cx);
                match result {
                    Ok(copy) => {
                        view.editor.update(cx, |editor, cx| {
                            editor.open(OpenTarget::Existing(copy.clone()), cx);
                            editor.focus_when_ready(action_id("duplicate").into(), cx);
                        });
                        view.overlays.toast(
                            ToastSpec::success(format!("Duplicated as ‘{}’", name_of(&copy))),
                            cx,
                        );
                        cx.emit(WorkspaceEvent::Duplicated { source: name, copy });
                    }
                    Err(_) => {
                        view.toast_error(format!("Could not duplicate ‘{}’.", name_of(&name)), cx);
                    }
                }
                cx.notify();
            },
        )
        .detach();
    }

    /// Asks to delete the open profile, naming it and whether its exported
    /// launcher goes too; on Delete, drops pending edits and deletes.
    pub fn request_delete(&mut self, cx: &mut Context<Self>) {
        self.request_delete_inner(cx, true);
    }

    /// A Library menu owns its opener; the overlay restores that focus without targeting the
    /// editor toolbar, which may not be mounted.
    pub(super) fn request_library_delete(&mut self, cx: &mut Context<Self>) {
        self.request_delete_inner(cx, false);
    }

    fn request_delete_inner(&mut self, cx: &mut Context<Self>, restore_delete_button: bool) {
        let Some(name) = self.actionable(cx) else {
            return;
        };
        self.set_busy(Some(Busy::Deleting), cx);
        cx.notify();
        call(
            cx,
            self.actions.has_launcher(name.clone()),
            move |view: &mut Self, result, cx| match result {
                Ok(has_launcher) => {
                    view.confirm_delete(name, has_launcher, restore_delete_button, cx);
                }
                Err(_) => {
                    view.set_busy(None, cx);
                    view.toast_error(
                        format!(
                            "Could not check ‘{}’ for exported launchers.",
                            name_of(&name)
                        ),
                        cx,
                    );
                    cx.notify();
                }
            },
        )
        .detach();
    }

    fn confirm_delete(
        &mut self,
        name: String,
        has_launcher: bool,
        restore_delete_button: bool,
        cx: &mut Context<Self>,
    ) {
        let spec = ConfirmSpec::destructive(
            "Delete Profile",
            &delete_body(&name_of(&name), has_launcher),
            delete_label(has_launcher),
        );
        let weak = cx.weak_entity();
        let opened = self
            .overlays
            .confirm_then(spec, cx, move |confirmed, _, cx| {
                weak.update(cx, |view, cx| {
                    if confirmed {
                        view.delete(name, cx);
                    } else {
                        view.set_busy(None, cx);
                        if restore_delete_button {
                            view.editor.update(cx, |editor, cx| {
                                editor.focus_when_ready(action_id("delete").into(), cx);
                            });
                        }
                        cx.notify();
                    }
                })
                .ok();
            });
        if opened.is_none() {
            self.set_busy(None, cx);
            cx.notify();
        }
    }

    fn delete(&mut self, name: String, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        let list = self.actions.list();
        call(cx, list, move |view: &mut Self, names, cx| {
            let names = names.unwrap_or_default();
            view.editor.update(cx, |editor, cx| {
                editor.discard_autosave_then(cx, move |_, cx| {
                    cx.defer(move |cx| {
                        weak.update(cx, |view, cx| view.run_delete(name, names, cx))
                            .ok();
                    });
                });
            });
        })
        .detach();
    }

    fn run_delete(&mut self, name: String, names: Vec<String>, cx: &mut Context<Self>) {
        call(
            cx,
            self.actions.delete(name.clone()),
            move |view: &mut Self, result, cx| {
                view.set_busy(None, cx);
                match result {
                    Ok(()) => {
                        let next = next_after_delete(&names, &name);
                        if !view.host_selects_profile {
                            let target = next.clone().map_or(OpenTarget::New, OpenTarget::Existing);
                            view.editor.update(cx, |editor, cx| editor.open(target, cx));
                        }
                        view.overlays.toast(
                            ToastSpec::success(format!("Deleted ‘{}’", name_of(&name))),
                            cx,
                        );
                        cx.emit(WorkspaceEvent::Deleted { name, next });
                    }
                    Err(_) => {
                        // Reopen it so autosave runs again on what is on disk.
                        view.editor.update(cx, |editor, cx| {
                            editor.open(OpenTarget::Existing(name.clone()), cx);
                        });
                        view.toast_error(format!("Could not delete ‘{}’.", name_of(&name)), cx);
                    }
                }
                cx.notify();
            },
        )
        .detach();
    }

    /// Before a new profile's first save: when a saved profile has the same
    /// name, review what replaces it (Classic saves upsert silently; the
    /// editor's port notes this review as YAN-887's).
    pub(super) fn review_new_save(&mut self, request: SaveReviewRequest, cx: &mut Context<Self>) {
        call(
            cx,
            self.actions.list(),
            move |view: &mut Self, names, cx| {
                let taken = match names {
                    Ok(names) => names.contains(&request.name),
                    Err(_) => {
                        // Unknown: never replace a saved profile unreviewed.
                        view.toast_error(
                            "Could not check for a saved profile with this name; nothing was saved."
                                .to_owned(),
                            cx,
                        );
                        return;
                    }
                };
                if !taken {
                    (request.proceed)(cx);
                    return;
                }
                let spec = ReviewSpec {
                    title: "Replace saved profile?".to_owned(),
                    status: "Replaces a saved profile".to_owned(),
                    tone: Tone::Warning,
                    rows: vec![
                        ("Profile name".to_owned(), request.name.clone()),
                        ("Runner".to_owned(), request.method.to_owned()),
                        ("Executable".to_owned(), request.executable.clone()),
                        ("Prefix".to_owned(), request.prefix.clone()),
                    ],
                    description: format!(
                        "A profile named ‘{}’ already exists. Saving replaces it with this one.",
                        name_of(&request.name)
                    ),
                    confirm_label: "Replace Profile".to_owned(),
                    destructive: true,
                };
                let proceed = request.proceed;
                let opened = review::open(
                    &view.overlays,
                    spec,
                    move |confirmed, _, cx| {
                        if confirmed {
                            proceed(cx);
                        }
                    },
                    cx,
                );
                if opened.is_none() {
                    view.toast_error("Close the open dialog first.".to_owned(), cx);
                }
            },
        )
        .detach();
    }
}

fn actions_bar(
    view: &WeakEntity<ProfileWorkspaceView>,
    enabled: bool,
    busy: Option<Busy>,
    history: bool,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let label = |action: Busy, idle: &'static str, running: &'static str| {
        if busy == Some(action) {
            running
        } else {
            idle
        }
    };
    let button = |action: &str,
                  label: &'static str,
                  variant: ButtonVariant,
                  run: fn(&mut ProfileWorkspaceView, &mut Context<ProfileWorkspaceView>),
                  focus: &mut FocusLayer,
                  cx: &mut App| {
        let face = styles::button(&theme, variant, ButtonSize::Compact)
            .apply(div().id("button-face"), enabled)
            .flex()
            .items_center()
            .justify_center()
            .when(!enabled, |face| face.opacity(0.5))
            .child(label);
        let view = view.clone();
        Focusable::new(
            action_id(action),
            Zone::Content,
            A11y::new(Role::Button, label),
            face,
        )
        .disabled(!enabled)
        // Busy disables the bar while an action runs; the pressed button keeps focus, and a
        // cancelled dialog returns to it (YAN-2805).
        .keep_focus_while_disabled()
        .on_activate(move |_, cx| {
            view.update(cx, run).ok();
        })
        .build(focus, window, cx)
    };
    let duplicate = button(
        "duplicate",
        label(Busy::Duplicating, "Duplicate", "Duplicating…"),
        ButtonVariant::Secondary,
        ProfileWorkspaceView::request_duplicate,
        focus,
        cx,
    );
    let rename = button(
        "rename",
        label(Busy::Renaming, "Rename", "Renaming…"),
        ButtonVariant::Secondary,
        ProfileWorkspaceView::request_rename,
        focus,
        cx,
    );
    let delete = button(
        "delete",
        label(Busy::Deleting, "Delete", "Deleting…"),
        ButtonVariant::Danger,
        ProfileWorkspaceView::request_delete,
        focus,
        cx,
    );
    let history = history.then(|| {
        button(
            "config-history",
            "Config History",
            ButtonVariant::Secondary,
            ProfileWorkspaceView::request_history,
            focus,
            cx,
        )
    });
    let has_launcher = view
        .upgrade()
        .is_some_and(|entity| entity.read(cx).has_launcher_export());
    let launcher = if has_launcher {
        Some(button(
            super::LAUNCHER_ACTION,
            "Export Launcher…",
            ButtonVariant::Secondary,
            ProfileWorkspaceView::request_launcher_export,
            focus,
            cx,
        ))
    } else {
        None
    };
    let exchange = super::exchange_bar::exchange_buttons(view, enabled, focus, window, cx);
    div()
        .id(format!("{ID_PREFIX}.actions"))
        .role(gpui::Role::Toolbar)
        .aria_label("Profile actions")
        .flex()
        .flex_wrap()
        .items_center()
        .gap(theme.spacing(8.0))
        .child(duplicate)
        .child(rename)
        .children(history)
        .children(exchange)
        .children(launcher)
        .child(div().flex_1())
        .child(delete)
        .into_any_element()
}
