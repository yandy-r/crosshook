//! The launcher preview and its copy and save controls.

use std::cell::RefCell;
use std::rc::Rc;

use crosshook_view_model::profile::launcher_export::{Busy, LauncherExportIntent, PreviewFile};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::overlay::{
    DialogRole, DismissPolicy, ModalCx, ModalId, ModalSpec, Overlays,
};
use crosshook_widgets::parts::alert_line;
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{self, ButtonVariant, TextRole};
use crosshook_widgets::theme::Theme;
use gpui::{div, AnyElement, App, IntoElement as _, ParentElement as _, Window};

use super::read_only::file_block;
use super::{
    close, close_when_idle, scroll_frame, send, LauncherState, ProfileWorkspaceView, Weak, CLOSE,
};
use crate::platform::clipboard::COPY_RETRY;
use crate::screens::profiles::dialogs;

/// Focus suffixes of the preview dialog's controls.
pub const COPY_SCRIPT: &str = "copy-script";
pub const COPY_DESKTOP: &str = "copy-desktop";
pub const SAVE_SCRIPT: &str = "save-script";
pub const SAVE_DESKTOP: &str = "save-desktop";

/// Opens the preview dialog over the export dialog; `None` when the
/// overlay stack is full.
pub(in crate::screens::profiles::workspace) fn open_preview(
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
            cx,
        ),
        file_block(
            &theme,
            "Desktop Entry",
            "launcher.preview.desktop",
            &preview.desktop_entry,
            cx,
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
        dialogs::busy_button(
            mcx,
            focus,
            SAVE_SCRIPT,
            save_label(PreviewFile::Script, "Save Script…"),
            ButtonVariant::Secondary,
            !idle,
            send(weak, LauncherExportIntent::Save(PreviewFile::Script)),
            window,
            cx,
        ),
        dialogs::busy_button(
            mcx,
            focus,
            SAVE_DESKTOP,
            save_label(PreviewFile::DesktopEntry, "Save Desktop Entry…"),
            ButtonVariant::Secondary,
            !idle,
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
    let feedback = state
        .copy_unconfirmed
        .then(|| alert_line(&theme, "launcher.preview.copy", COPY_RETRY, cx));
    scroll_frame(
        &theme,
        title,
        "launcher.preview.body",
        body,
        feedback,
        buttons,
    )
}
