//! Opens overlays from the gallery and reports their lifecycle.

use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::overlay::{
    AlertSpec, AnchorTarget, ConfirmSpec, DismissReason, ModalCx, ModalSpec, OverlayId, Placement,
    Severity, ToastSpec,
};
use crosshook_widgets::theme::styles::ButtonVariant;
use gpui::{App, Window};

use super::{Gallery, Gate, Ui};

/// Where the popover opens when no control has focus, in logical pixels.
const POPOVER_FALLBACK: (f32, f32) = (400.0, 300.0);

/// What a modal or popover prints when it closes.
fn report_close(name: &'static str) -> impl Fn(OverlayId, DismissReason, &mut Window, &mut App) {
    move |id, reason, _, _| println!("close {name} {} {reason:?}", id.get())
}

impl Gallery {
    pub(super) fn gate(&self) -> Gate {
        Gate(self.me.clone())
    }

    /// Opens a modal. The first has a button that opens a second (`nested`), which has none.
    pub(super) fn open_modal(&self, nested: bool, cx: &mut App) {
        let (name, title) = if nested {
            ("nested", "Nested modal")
        } else {
            ("modal", "Modal")
        };
        let gate = self.gate();
        let spec = ModalSpec::new(title).on_dismiss(report_close(name));
        let content =
            move |mcx: &ModalCx, focus: &mut FocusLayer, window: &mut Window, cx: &mut App| {
                let mut ui = Ui::new(focus, window, cx);
                let mut buttons = Vec::new();
                if !nested {
                    let gate = gate.clone();
                    buttons.push(ui.modal_button(
                        mcx,
                        "nested",
                        "Open nested modal",
                        ButtonVariant::Secondary,
                        move |_, cx| gate.with(cx, |g, cx| g.open_modal(true, cx)),
                    ));
                }
                let (gate, id) = (gate.clone(), mcx.id);
                buttons.push(ui.modal_button(
                    mcx,
                    "close",
                    "Close",
                    ButtonVariant::Primary,
                    move |_, cx| gate.with(cx, |g, cx| g.overlays.close(id, cx)),
                ));
                ui.panel(title, "Escape closes only the top modal.", buttons)
            };
        report_open(name, self.overlays.open_modal(spec, content, cx).is_some());
    }

    /// Opens a confirm; its answer is printed once it has closed and focus is restored.
    pub(super) fn open_confirm(&self, destructive: bool, cx: &mut App) {
        let (name, spec) = if destructive {
            let spec =
                ConfirmSpec::destructive("Delete profile", "This cannot be undone.", "Delete");
            ("confirm.destructive", spec)
        } else {
            let spec = ConfirmSpec::new("Apply changes", "Apply the pending changes?");
            ("confirm", spec)
        };
        let opened = self
            .overlays
            .confirm_then_with_reason(spec, cx, |outcome, _, _| {
                println!("confirm {} {:?}", outcome.answer, outcome.reason);
            });
        report_open(name, opened.is_some());
    }

    /// Opens an alert; the awaited answer is printed once it has closed.
    pub(super) fn open_alert(&self, cx: &mut App) {
        let spec =
            AlertSpec::new("Profile saved", "The profile was saved.").severity(Severity::Warning);
        let answer = self.overlays.alert(spec, cx);
        println!("open alert");
        cx.spawn(async move |_| {
            let outcome = answer.with_reason().await;
            println!("alert {} {:?}", outcome.answer, outcome.reason);
        })
        .detach();
    }

    /// Opens a popover below the focused control, holding a focusable of its own.
    pub(super) fn open_popover(&self, cx: &mut App) {
        let anchor = self.focus.focused_rect().map_or(
            AnchorTarget::Point {
                x: POPOVER_FALLBACK.0,
                y: POPOVER_FALLBACK.1,
            },
            AnchorTarget::Rect,
        );
        let gate = self.gate();
        let spec = ModalSpec::new("Popover").on_dismiss(report_close("popover"));
        let content =
            move |mcx: &ModalCx, focus: &mut FocusLayer, window: &mut Window, cx: &mut App| {
                let mut ui = Ui::new(focus, window, cx);
                let (gate, id) = (gate.clone(), mcx.id);
                let close = ui.modal_button(
                    mcx,
                    "close",
                    "Got it",
                    ButtonVariant::Primary,
                    move |_, cx| gate.with(cx, |g, cx| g.overlays.close(id, cx)),
                );
                ui.panel(
                    "Popover",
                    "Focus stays inside until it closes.",
                    vec![close],
                )
            };
        let opened = self
            .overlays
            .open_popover(anchor, Placement::BELOW_START, spec, content, cx);
        report_open("popover", opened.is_some());
    }

    pub(super) fn toast(&self, spec: ToastSpec, cx: &mut App) {
        let id = self.overlays.toast(spec, cx);
        println!("toast {} shown", id.0);
    }
}

fn report_open(name: &str, opened: bool) {
    if opened {
        println!("open {name}");
    } else {
        println!("open {name} refused: the stack is full");
    }
}
