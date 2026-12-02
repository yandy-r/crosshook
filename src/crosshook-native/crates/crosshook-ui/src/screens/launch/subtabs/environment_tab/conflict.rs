//! The Environment tab's conflict prompt: the profile changed on disk while
//! its variables had unsaved edits. With the host's overlays it is the profile
//! editor's dialog ("Decide later", "Reload from disk", "Keep my changes");
//! Escape closes it without choosing, the conflict stays open and the chip's
//! Resolve shows it again. Without overlays the view draws the Trainer tab's
//! inline choice instead ([`super::view`]).

use crosshook_widgets::overlay::{DialogRole, DismissPolicy, ModalSpec};
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::ButtonVariant;
use crosshook_widgets::theme::Theme;
use gpui::Context;

use super::EnvironmentTab;
use crate::screens::profiles::dialogs;
use crate::screens::profiles::section_autosave::SectionAutosaveHost as _;

/// Dialog title.
pub(super) const TITLE: &str = "Profile changed on disk";

fn body(name: &str) -> String {
    let name = one_line(name, 80);
    format!("‘{name}’ was changed outside this tab while you had unsaved environment variables. Keep my changes writes them over the newer file; Reload from disk drops them.")
}

/// Opens the dialog for the open conflict, unless it is already showing.
pub(super) fn open(tab: &mut EnvironmentTab, cx: &mut Context<EnvironmentTab>) {
    let Some(overlays) = tab.overlays.clone() else {
        return;
    };
    if tab
        .conflict_modal
        .is_some_and(|id| overlays.is_open(id, cx))
    {
        return;
    }
    let Some(name) = tab.profile().map(str::to_owned) else {
        return;
    };
    let weak = cx.weak_entity();
    let on_close = cx.weak_entity();
    let spec = ModalSpec::new(TITLE)
        .role(DialogRole::AlertDialog)
        .dismiss(DismissPolicy::DIALOG)
        .description(&body(&name))
        // It can open while the user types: start on "Decide later", so a
        // stray Enter or Space never picks a side.
        .initial_focus("later")
        .on_dismiss(move |closed, _, _, cx| {
            on_close
                .update(cx, |tab, _| {
                    if tab.conflict_modal == Some(closed) {
                        tab.conflict_modal = None;
                    }
                })
                .ok();
        });
    let opened = overlays.open_modal(
        spec,
        move |mcx, focus, window, cx| {
            let theme = Theme::global(cx).clone();
            let later = dialogs::button(
                mcx,
                focus,
                "later",
                "Decide later",
                ButtonVariant::Ghost,
                true,
                choose(&weak, None),
                window,
                cx,
            );
            let reload = dialogs::button(
                mcx,
                focus,
                "reload",
                "Reload from disk",
                ButtonVariant::Secondary,
                true,
                choose(&weak, Some(false)),
                window,
                cx,
            );
            let keep = dialogs::button(
                mcx,
                focus,
                "keep",
                "Keep my changes",
                ButtonVariant::Primary,
                true,
                choose(&weak, Some(true)),
                window,
                cx,
            );
            dialogs::frame(
                &theme,
                TITLE,
                vec![dialogs::paragraph(&theme, body(&name))],
                vec![later, reload, keep],
            )
        },
        cx,
    );
    tab.conflict_modal = opened;
}

/// The chip's Resolve: shows the dialog again.
pub(super) fn reopen(tab: &mut EnvironmentTab, cx: &mut Context<EnvironmentTab>) {
    open(tab, cx);
}

/// Closes the dialog, if showing; the conflict stays as it is.
pub(super) fn close(tab: &mut EnvironmentTab, cx: &mut Context<EnvironmentTab>) {
    if let (Some(overlays), Some(id)) = (tab.overlays.clone(), tab.conflict_modal.take()) {
        overlays.close(id, cx);
    }
}

/// A conflict button's action: `None` closes the dialog ("Decide later"),
/// `Some(keep_mine)` closes it and resolves.
fn choose(
    weak: &gpui::WeakEntity<EnvironmentTab>,
    keep_mine: Option<bool>,
) -> impl Fn(&mut gpui::Window, &mut gpui::App) + 'static {
    let weak = weak.clone();
    move |_, cx| {
        weak.update(cx, |tab, cx| match keep_mine {
            Some(keep_mine) => tab.choose(keep_mine, cx),
            None => close(tab, cx),
        })
        .ok();
    }
}

impl EnvironmentTab {
    /// A conflict button: closes the dialog and resolves.
    fn choose(&mut self, keep_mine: bool, cx: &mut Context<Self>) {
        close(self, cx);
        self.section_resolve(keep_mine, cx);
    }
}
