//! The launcher export dialog and the launcher preview dialog (Classic
//! `LauncherExport` panel and `LauncherPreviewModal`), drawn from the shared
//! [`LauncherState`]. Every control sends an intent to the workspace.

use std::cell::RefCell;
use std::rc::Rc;

use crosshook_view_model::profile::launcher_export::{
    Busy, LauncherExportIntent, LauncherExportModel, PreviewFile, StatusKind,
};
use crosshook_widgets::focus::{FocusLayer, Zone};
use crosshook_widgets::form::{Field, TextInput};
use crosshook_widgets::overlay::{
    DialogRole, DismissPolicy, DismissReason, ModalCx, ModalId, ModalSpec, Overlays,
};
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{self, ButtonVariant, TextRole, Tone};
use crosshook_widgets::theme::{LengthToken, Theme};
use gpui::{
    div, AnyElement, App, InteractiveElement as _, IntoElement as _, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, WeakEntity, Window,
};

use super::launcher::LauncherState;
use super::ProfileWorkspaceView;
use crate::screens::profiles::dialogs;

/// Main dialog title.
pub const TITLE: &str = "Export Launcher";
/// Focus suffixes of the main dialog's controls.
pub const NAME_FIELD: &str = "launcher-name";
pub const EXPORT: &str = "export";
pub const PREVIEW: &str = "preview";
pub const RESET: &str = "reset";
pub const DELETE: &str = "delete";
pub const REEXPORT: &str = "reexport";
pub const CLOSE: &str = "close";
/// Focus suffixes of the preview dialog's controls.
pub const COPY_SCRIPT: &str = "copy-script";
pub const COPY_DESKTOP: &str = "copy-desktop";
pub const SAVE_SCRIPT: &str = "save-script";
pub const SAVE_DESKTOP: &str = "save-desktop";

/// Tallest dialog body before it scrolls (logical pixels, scaled).
const BODY_HEIGHT: f32 = 380.0;

/// Classic's helper under the name field.
const NAME_HELP: &str =
    "CrossHook appends \" - Trainer\" to the exported launcher title. Enter only the base launcher name here.";

type Weak = WeakEntity<ProfileWorkspaceView>;

fn send(weak: &Weak, intent: LauncherExportIntent) -> impl Fn(&mut Window, &mut App) + 'static {
    let weak = weak.clone();
    move |_, cx| {
        let intent = intent.clone();
        weak.update(cx, |view, cx| view.launcher_send(intent, cx))
            .ok();
    }
}

fn close(overlays: &Overlays, id: Rc<RefCell<Option<ModalId>>>) -> impl Fn(&mut Window, &mut App) {
    let overlays = overlays.downgrade();
    move |_, cx| {
        if let (Some(overlays), Some(id)) = (overlays.upgrade(), *id.borrow()) {
            overlays.close(id, cx);
        }
    }
}

/// Escape, B or an outside click close the dialog only while nothing runs,
/// so an answer can never land after the dialog was reopened.
fn close_when_idle(
    overlays: &Overlays,
    state: &Rc<RefCell<LauncherState>>,
    id: &Rc<RefCell<Option<ModalId>>>,
) -> impl Fn(DismissReason, &mut Window, &mut App) + 'static {
    let overlays = overlays.downgrade();
    let state = Rc::downgrade(state);
    let id = id.clone();
    move |_, _, cx| {
        let idle = state
            .upgrade()
            .is_some_and(|state| state.borrow().model.busy().is_none());
        if let (true, Some(overlays), Some(id)) = (idle, overlays.upgrade(), *id.borrow()) {
            overlays.close(id, cx);
        }
    }
}

/// Opens the export dialog; `None` when the overlay stack is full.
pub(super) fn open_main(
    overlays: &Overlays,
    state: Rc<RefCell<LauncherState>>,
    weak: Weak,
    cx: &mut App,
) -> Option<ModalId> {
    let id_slot: Rc<RefCell<Option<ModalId>>> = Rc::default();
    let on_close = weak.clone();
    let spec = ModalSpec::new(TITLE)
        .role(DialogRole::Dialog)
        .dismiss(DismissPolicy::DIALOG)
        .width(640.0)
        .initial_focus(NAME_FIELD)
        .on_dismiss_request(close_when_idle(overlays, &state, &id_slot))
        .on_dismiss(move |_, _, _, cx| {
            on_close
                .update(cx, ProfileWorkspaceView::launcher_dialog_closed)
                .ok();
        });
    let closer = close(overlays, id_slot.clone());
    let closer = Rc::new(closer);
    let id = overlays.open_modal(
        spec,
        move |mcx, focus, window, cx| {
            let state = state.borrow();
            let closer = closer.clone();
            main_content(
                &state,
                &weak,
                move |w, cx| closer(w, cx),
                mcx,
                focus,
                window,
                cx,
            )
        },
        cx,
    )?;
    *id_slot.borrow_mut() = Some(id);
    Some(id)
}

#[allow(clippy::too_many_arguments)]
fn main_content(
    state: &LauncherState,
    weak: &Weak,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let model = &state.model;
    let busy = model.busy();
    let mut body: Vec<AnyElement> = Vec::new();
    if model.unsupported() {
        body.push(dialogs::paragraph(
            &theme,
            "Launcher export is available for Steam and Proton launch methods only.",
        ));
    } else {
        // The field is drawn while the context loads too, so the dialog
        // opens focused on it.
        body.push(name_field(state, weak, mcx, focus, window, cx));
        body.push(dialogs::paragraph(&theme, NAME_HELP));
        if model.is_loading() {
            body.push(dialogs::paragraph(&theme, "Checking launcher files…"));
        }
        if let Some(context) = model.context() {
            let icon = if context.icon_path.trim().is_empty() {
                "Use the launcher icon field from the current profile".to_owned()
            } else {
                context.icon_path.clone()
            };
            body.push(fact_row(&theme, "Launcher Icon", &icon));
            for (label, value) in &context.facts {
                body.push(fact_row(&theme, label, value));
            }
        }
    }
    if let Some(message) = model.message() {
        body.push(line(&theme, Tone::Success, message, "launcher.message"));
    }
    if let Some(error) = model.error() {
        body.push(line(&theme, Tone::Danger, error, "launcher.error"));
    }
    if let Some(result) = model.result() {
        body.push(
            div()
                .flex()
                .flex_col()
                .gap(theme.spacing(2.0))
                .child(
                    styles::text(&theme, TextRole::Body)
                        .apply(div())
                        .child(SharedString::from(format!(
                            "Exported {}",
                            one_line(&result.display_name, 120)
                        ))),
                )
                .child(fact_row(&theme, "Script", &result.script))
                .child(fact_row(&theme, "Desktop entry", &result.desktop_entry))
                .child(fact_row(&theme, "Slug", &result.slug))
                .into_any_element(),
        );
    }
    if let Some(context) = model.context() {
        let kind = context.status.kind();
        body.push(status_row(&theme, kind));
        if kind == StatusKind::Stale {
            body.push(dialogs::paragraph(
                &theme,
                format!("Current slug: {}", one_line(&context.status.slug, 80)),
            ));
            body.push(dialogs::button(
                mcx,
                focus,
                REEXPORT,
                "Re-export Launcher",
                ButtonVariant::Secondary,
                model.can_export(),
                send(weak, LauncherExportIntent::Export),
                window,
                cx,
            ));
        }
    }
    let buttons = main_buttons(model, busy, weak, on_close, mcx, focus, window, cx);
    scroll_frame(&theme, TITLE, "launcher.body", body, buttons)
}

#[allow(clippy::too_many_arguments)]
fn main_buttons(
    model: &LauncherExportModel,
    busy: Option<Busy>,
    weak: &Weak,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    let mut buttons = Vec::new();
    if model.can_delete() {
        buttons.push(dialogs::button(
            mcx,
            focus,
            DELETE,
            if busy == Some(Busy::Deleting) {
                "Deleting…"
            } else {
                "Delete Launcher"
            },
            ButtonVariant::Danger,
            busy.is_none() && model.confirm().is_none(),
            send(weak, LauncherExportIntent::RequestDelete),
            window,
            cx,
        ));
    }
    buttons.push(dialogs::button(
        mcx,
        focus,
        RESET,
        "Reset",
        ButtonVariant::Secondary,
        busy.is_none() && model.context().is_some(),
        send(weak, LauncherExportIntent::Reset),
        window,
        cx,
    ));
    buttons.push(dialogs::button(
        mcx,
        focus,
        PREVIEW,
        if busy == Some(Busy::Previewing) {
            "Loading…"
        } else {
            "Preview Launcher"
        },
        ButtonVariant::Secondary,
        model.can_export(),
        send(weak, LauncherExportIntent::Preview),
        window,
        cx,
    ));
    buttons.push(dialogs::button(
        mcx,
        focus,
        EXPORT,
        if busy == Some(Busy::Exporting) {
            "Exporting…"
        } else {
            "Export Launcher"
        },
        ButtonVariant::Primary,
        model.can_export(),
        send(weak, LauncherExportIntent::Export),
        window,
        cx,
    ));
    buttons.push(dialogs::button(
        mcx,
        focus,
        CLOSE,
        "Close",
        ButtonVariant::Ghost,
        busy.is_none(),
        on_close,
        window,
        cx,
    ));
    buttons
}

fn name_field(
    state: &LauncherState,
    weak: &Weak,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let field_id = mcx.focus_id(NAME_FIELD).as_str().to_owned();
    let change = weak.clone();
    let input = TextInput::new(
        field_id.clone(),
        &state.input,
        state.model.name().to_owned(),
    )
    .label("Launcher Name")
    .placeholder("Elden Ring")
    .zone(Zone::Overlay)
    .layer(mcx.layer)
    .disabled(state.model.busy().is_some())
    .on_change(move |value, _, cx| {
        change
            .update(cx, |view, cx| {
                view.launcher_send(LauncherExportIntent::NameChanged(value), cx);
            })
            .ok();
    })
    .build(focus, window, cx);
    Field::new(field_id, "Launcher Name")
        .child(input)
        .into_any_element()
}

fn fact_row(theme: &Theme, label: &str, value: &str) -> AnyElement {
    div()
        .flex()
        .gap(theme.spacing(12.0))
        .child(
            styles::text(theme, TextRole::Caption)
                .apply(div())
                .min_w(theme.spacing(160.0))
                .child(label.to_owned()),
        )
        .child(
            styles::text(theme, TextRole::Body)
                .apply(div())
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .child(SharedString::from(one_line(value, 240))),
        )
        .into_any_element()
}

fn line(theme: &Theme, tone: Tone, text: &str, id: &'static str) -> AnyElement {
    styles::tone(theme, tone)
        .apply(styles::text(theme, TextRole::Body).apply(div()))
        .id(id)
        .role(if tone == Tone::Danger {
            gpui::Role::Alert
        } else {
            gpui::Role::Status
        })
        .aria_label(SharedString::from(text.to_owned()))
        .border(theme.scaled(1.0))
        .rounded(theme.length(LengthToken::RadiusMd))
        .p(theme.spacing(8.0))
        .child(SharedString::from(one_line(text, 400)))
        .into_any_element()
}

fn status_row(theme: &Theme, kind: StatusKind) -> AnyElement {
    let tone = match kind {
        StatusKind::Exported => Tone::Success,
        StatusKind::NotExported => Tone::Neutral,
        StatusKind::Stale | StatusKind::Partial => Tone::Warning,
    };
    let chip = styles::tone(theme, tone)
        .apply(styles::text(theme, TextRole::Caption).apply(div()))
        .border(theme.scaled(1.0))
        .rounded(theme.length(LengthToken::RadiusMd))
        .px(theme.spacing(8.0))
        .py(theme.spacing(2.0))
        .child(kind.label());
    div()
        .id("launcher.status")
        .role(gpui::Role::Status)
        .aria_label(SharedString::from(format!(
            "{}: {}",
            kind.label(),
            kind.message()
        )))
        .flex()
        .items_center()
        .gap(theme.spacing(8.0))
        .child(chip)
        .child(
            styles::text(theme, TextRole::Body)
                .apply(div())
                .child(kind.message()),
        )
        .into_any_element()
}

/// Opens the preview dialog over the export dialog; `None` when the
/// overlay stack is full.
pub(super) fn open_preview(
    overlays: &Overlays,
    state: Rc<RefCell<LauncherState>>,
    weak: Weak,
    cx: &mut App,
) -> Option<ModalId> {
    let title = state
        .borrow()
        .model
        .preview()
        .map(|p| one_line(&p.display_name, 120))
        .unwrap_or_default();
    let id_slot: Rc<RefCell<Option<ModalId>>> = Rc::default();
    let on_close = weak.clone();
    let spec = ModalSpec::new(title.clone())
        .role(DialogRole::Dialog)
        .dismiss(DismissPolicy::DIALOG)
        .width(760.0)
        .initial_focus(CLOSE)
        .on_dismiss_request(close_when_idle(overlays, &state, &id_slot))
        .on_dismiss(move |_, _, _, cx| {
            on_close
                .update(cx, ProfileWorkspaceView::launcher_preview_closed)
                .ok();
        });
    let closer = Rc::new(close(overlays, id_slot.clone()));
    let id = overlays.open_modal(
        spec,
        move |mcx, focus, window, cx| {
            let state = state.borrow();
            let closer = closer.clone();
            preview_content(
                &state,
                &title,
                &weak,
                move |w, cx| closer(w, cx),
                mcx,
                focus,
                window,
                cx,
            )
        },
        cx,
    )?;
    *id_slot.borrow_mut() = Some(id);
    Some(id)
}

#[allow(clippy::too_many_arguments)]
fn preview_content(
    state: &LauncherState,
    title: &str,
    weak: &Weak,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let Some(preview) = state.model.preview() else {
        return div().into_any_element();
    };
    let saving = state.model.busy();
    let idle = saving.is_none();
    let eyebrow = styles::text(&theme, TextRole::Eyebrow)
        .apply(div())
        .child("Launcher preview")
        .into_any_element();
    let body = vec![
        eyebrow,
        file_block(
            &theme,
            "Launcher Script",
            "launcher.preview.script",
            &preview.script,
        ),
        file_block(
            &theme,
            "Desktop Entry",
            "launcher.preview.desktop",
            &preview.desktop_entry,
        ),
    ];
    let save_label = |file: PreviewFile, idle_label: &'static str| {
        if saving == Some(Busy::Saving(file)) {
            "Saving…"
        } else {
            idle_label
        }
    };
    let buttons = vec![
        dialogs::button(
            mcx,
            focus,
            COPY_SCRIPT,
            "Copy Script",
            ButtonVariant::Ghost,
            true,
            send(weak, LauncherExportIntent::Copy(PreviewFile::Script)),
            window,
            cx,
        ),
        dialogs::button(
            mcx,
            focus,
            COPY_DESKTOP,
            "Copy Desktop Entry",
            ButtonVariant::Ghost,
            true,
            send(weak, LauncherExportIntent::Copy(PreviewFile::DesktopEntry)),
            window,
            cx,
        ),
        dialogs::button(
            mcx,
            focus,
            SAVE_SCRIPT,
            save_label(PreviewFile::Script, "Save Script…"),
            ButtonVariant::Secondary,
            idle,
            send(weak, LauncherExportIntent::Save(PreviewFile::Script)),
            window,
            cx,
        ),
        dialogs::button(
            mcx,
            focus,
            SAVE_DESKTOP,
            save_label(PreviewFile::DesktopEntry, "Save Desktop Entry…"),
            ButtonVariant::Secondary,
            idle,
            send(weak, LauncherExportIntent::Save(PreviewFile::DesktopEntry)),
            window,
            cx,
        ),
        dialogs::button(
            mcx,
            focus,
            CLOSE,
            "Close",
            ButtonVariant::Ghost,
            idle,
            on_close,
            window,
            cx,
        ),
    ];
    scroll_frame(&theme, title, "launcher.preview.body", body, buttons)
}

/// A titled, scrollable monospace block holding a generated file.
fn file_block(theme: &Theme, title: &'static str, id: &'static str, text: &str) -> AnyElement {
    let lines = text.lines().map(|line| {
        styles::text(theme, TextRole::Mono)
            .apply(div())
            .min_h(theme.spacing(16.0))
            .child(SharedString::from(line.to_owned()))
    });
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(4.0))
        .child(
            styles::text(theme, TextRole::Caption)
                .apply(div())
                .child(title),
        )
        .child(
            styles::surface(theme, styles::SurfaceKind::Inset)
                .apply(div())
                .id(id)
                .aria_label(title)
                .max_h(theme.spacing(160.0))
                .overflow_y_scroll()
                .p(theme.spacing(8.0))
                .children(lines),
        )
        .into_any_element()
}

/// The title, the body in a scroll area of bounded height and the button
/// row, so the buttons stay on screen however long the body is.
fn scroll_frame(
    theme: &Theme,
    title: &str,
    id: &'static str,
    body: Vec<AnyElement>,
    buttons: Vec<AnyElement>,
) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(16.0))
        .child(
            styles::text(theme, TextRole::Heading)
                .apply(div().overflow_hidden())
                .child(title.to_owned()),
        )
        .child(
            div()
                .id(id)
                .flex()
                .flex_col()
                .gap(theme.spacing(12.0))
                .max_h(theme.spacing(BODY_HEIGHT))
                .overflow_y_scroll()
                .children(body),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .justify_end()
                .gap(theme.spacing(8.0))
                .children(buttons),
        )
        .into_any_element()
}
