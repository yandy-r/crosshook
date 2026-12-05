//! The confirm and alert dialogs: the content of a modal with a title, a body and one or two
//! buttons.
//!
//! A confirm opens focused on Cancel, and Cancel is drawn first, so Tab order is Cancel then
//! Confirm. Confirm fails closed: it ignores activation for [`CONFIRM_ARM_DELAY`] after the dialog
//! opens, and its mouse path ignores a press that is part of a double click, so a key repeat or a
//! double click carried over from the opener cannot confirm. No API puts initial focus on
//! Confirm. An alert has a single OK button and resolves `true` when it is activated.
//!
//! The views here are only the content: [`ConfirmSpec::modal_spec`] and
//! [`AlertSpec::modal_spec`] give the matching [`ModalSpec`] (named by the title, escape-only
//! dismissal, initial focus on the safe button). The host decides what each result does.

use std::time::{Duration, Instant};
use std::{cell::Cell, rc::Rc};

use gpui::{
    canvas, div, App, ClickEvent, InteractiveElement as _, IntoElement, ParentElement as _,
    Styled as _, TouchDragEvent, TouchPhase, Window,
};

use crate::focus::{A11y, Role as FocusRole};
use crate::overlay::model::{DialogRole, DismissPolicy, Severity};
use crate::overlay::view::modal::{ContentFn, ModalSpec};
use crate::overlay::view::toast::{severity_icon, severity_tone};
use crate::overlay::MAX_TITLE_CHARS;
use crate::text::{debug_assert_path_free, one_line, sanitize};
use crate::theme::styles::{button, text, tone, ButtonSize, ButtonVariant, IconSize, TextRole};
use crate::theme::Theme;

/// How long after a confirm opens before its Confirm button responds.
pub const CONFIRM_ARM_DELAY: Duration = Duration::from_millis(400);

/// The most characters of a dialog body.
pub const MAX_BODY_CHARS: usize = 600;

const MAX_DETAILS_CHARS: usize = 4096;

/// The most characters of a button label.
pub const MAX_LABEL_CHARS: usize = 40;

/// The default Confirm label.
pub const DEFAULT_CONFIRM_LABEL: &str = "Confirm";

/// The default Cancel label.
pub const DEFAULT_CANCEL_LABEL: &str = "Cancel";

/// The default OK label of an alert.
pub const DEFAULT_OK_LABEL: &str = "OK";

/// The focus-id suffix of the Cancel button.
const CANCEL_SUFFIX: &str = "cancel";

/// The focus-id suffix of the Confirm button.
const CONFIRM_SUFFIX: &str = "confirm";

/// The focus-id suffix of an alert's OK button.
const OK_SUFFIX: &str = "ok";

/// Gap between the parts of the dialog, in logical pixels.
const GAP: f32 = 12.0;

/// Gap between the buttons, in logical pixels.
const BUTTON_GAP: f32 = 8.0;

/// The Confirm face is dimmed until the arming deadline.
const UNARMED_OPACITY: f32 = 0.55;

/// Whether a confirm opened at `opened_at` accepts Confirm at `now`.
pub fn armed(opened_at: Instant, now: Instant) -> bool {
    now.saturating_duration_since(opened_at) >= CONFIRM_ARM_DELAY
}

/// What a confirm dialog says and offers. Every text field is flattened to one line at
/// construction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfirmSpec {
    /// The headline, and the accessible name of the dialog.
    pub title: String,
    /// The question or explanation.
    pub body: String,
    /// An optional detail paragraph displayed inside the scrolling dialog.
    pub details: Option<String>,
    /// The label of the Confirm button.
    pub confirm_label: String,
    /// The label of the Cancel button.
    pub cancel_label: String,
    /// Whether Confirm is destructive (a danger button in an alert dialog).
    pub destructive: bool,
}

impl ConfirmSpec {
    /// A non-destructive confirm with the default labels.
    pub fn new(title: &str, body: &str) -> Self {
        Self {
            title: title.to_owned(),
            body: body.to_owned(),
            details: None,
            confirm_label: DEFAULT_CONFIRM_LABEL.to_owned(),
            cancel_label: DEFAULT_CANCEL_LABEL.to_owned(),
            destructive: false,
        }
        .sanitized()
    }

    /// A destructive confirm whose Confirm button is labelled `confirm_label`.
    pub fn destructive(title: &str, body: &str, confirm_label: &str) -> Self {
        Self {
            destructive: true,
            ..Self::new(title, body)
        }
        .confirm_label(confirm_label)
    }

    /// Adds a detail paragraph whose length is independent of the accessible summary.
    pub fn details(mut self, details: &str) -> Self {
        self.details = Some(details.to_owned());
        self.sanitized()
    }

    /// Sets the Confirm label; the default when nothing printable is left.
    pub fn confirm_label(mut self, label: &str) -> Self {
        self.confirm_label = label.to_owned();
        self.sanitized()
    }

    /// Sets the Cancel label; the default when nothing printable is left.
    pub fn cancel_label(mut self, label: &str) -> Self {
        self.cancel_label = label.to_owned();
        self.sanitized()
    }

    /// The spec with every text field flattened again, so a field set directly (they are public)
    /// still reaches the screen sanitized. Flattening is idempotent.
    pub(crate) fn sanitized(self) -> Self {
        Self {
            title: one_line(&self.title, MAX_TITLE_CHARS),
            body: one_line(&self.body, MAX_BODY_CHARS),
            details: self
                .details
                .map(|details| one_line(&details, MAX_DETAILS_CHARS)),
            confirm_label: sanitize(&self.confirm_label, MAX_LABEL_CHARS, DEFAULT_CONFIRM_LABEL),
            cancel_label: sanitize(&self.cancel_label, MAX_LABEL_CHARS, DEFAULT_CANCEL_LABEL),
            destructive: self.destructive,
        }
    }

    /// The modal this confirm opens in: named by the title, closed by Escape only, and focused
    /// on Cancel.
    pub fn modal_spec(&self) -> ModalSpec {
        let buttons = buttons(self);
        ModalSpec::new(self.title.clone())
            .description(&self.body)
            .role(buttons.role)
            .dismiss(DismissPolicy::DIALOG)
            .initial_focus(buttons.initial)
    }
}

/// What an alert dialog says. Every text field is flattened to one line at construction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlertSpec {
    /// The headline, and the accessible name of the dialog.
    pub title: String,
    /// The explanation.
    pub body: String,
    /// The label of the OK button.
    pub ok_label: String,
    /// How serious the alert is; drives the icon and tone.
    pub severity: Severity,
}

impl AlertSpec {
    /// An informational alert with the default OK label.
    pub fn new(title: &str, body: &str) -> Self {
        Self {
            title: title.to_owned(),
            body: body.to_owned(),
            ok_label: DEFAULT_OK_LABEL.to_owned(),
            severity: Severity::Info,
        }
        .sanitized()
    }

    /// Sets how serious the alert is.
    pub fn severity(mut self, severity: Severity) -> Self {
        self.severity = severity;
        self
    }

    /// The spec with every text field flattened again; see [`ConfirmSpec::sanitized`].
    pub(crate) fn sanitized(self) -> Self {
        debug_assert_path_free(&self.title);
        debug_assert_path_free(&self.body);
        debug_assert_path_free(&self.ok_label);
        Self {
            title: one_line(&self.title, MAX_TITLE_CHARS),
            body: one_line(&self.body, MAX_BODY_CHARS),
            ok_label: sanitize(&self.ok_label, MAX_LABEL_CHARS, DEFAULT_OK_LABEL),
            severity: self.severity,
        }
    }

    /// The modal this alert opens in: an alert dialog named by the title, closed by Escape only,
    /// and focused on OK.
    pub fn modal_spec(&self) -> ModalSpec {
        ModalSpec::new(self.title.clone())
            .description(&self.body)
            .role(DialogRole::AlertDialog)
            .dismiss(DismissPolicy::DIALOG)
            .initial_focus(OK_SUFFIX)
    }
}

/// How the buttons of a confirm look and where it opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DialogButtons {
    /// The Cancel button's variant.
    pub cancel: ButtonVariant,
    /// The Confirm button's variant.
    pub confirm: ButtonVariant,
    /// The focus-id suffix the dialog opens focused on. Always Cancel.
    pub initial: &'static str,
    /// The role of the dialog surface.
    pub role: DialogRole,
}

/// The buttons of `spec`: a secondary Cancel, a primary or danger Confirm, initial focus on
/// Cancel, and an alert dialog role when destructive.
pub fn buttons(spec: &ConfirmSpec) -> DialogButtons {
    DialogButtons {
        cancel: ButtonVariant::Secondary,
        confirm: if spec.destructive {
            ButtonVariant::Danger
        } else {
            ButtonVariant::Primary
        },
        initial: CANCEL_SUFFIX,
        role: if spec.destructive {
            DialogRole::AlertDialog
        } else {
            DialogRole::Dialog
        },
    }
}

pub(crate) type ResultFn = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// The content of a confirm opened at `opened_at` (read from the executor clock); `on_result`
/// receives `true` only when an armed Confirm is activated, and `false` when Cancel is.
pub(crate) fn confirm_content(
    spec: ConfirmSpec,
    opened_at: Instant,
    on_result: ResultFn,
) -> ContentFn {
    let pressed_at = Rc::new(Cell::new(None));
    let touched_at = Rc::new(Cell::new(None));
    Rc::new(move |mcx, focus, window, cx| {
        let theme = Theme::global(cx).clone();
        let styles = buttons(&spec);

        let on_cancel = on_result.clone();
        let cancel = mcx
            .focusable(
                CANCEL_SUFFIX,
                A11y::new(FocusRole::Button, spec.cancel_label.clone()),
                button_label(&theme, styles.cancel, &spec.cancel_label, true),
            )
            .on_activate(move |window, cx| on_cancel(false, window, cx))
            .build(focus, window, cx);

        let on_confirm = on_result.clone();
        let pointer_confirm = on_result.clone();
        let press = pressed_at.clone();
        let release = pressed_at.clone();
        let touch_start = touched_at.clone();
        let touch_end = touched_at.clone();
        // GPUI reports a tap's synthetic mouse-down at release. Observe its initial gesture
        // offer without claiming the gesture, so scrolling and tap recognition still work.
        let touch_probe = canvas(
            |_, _, _| {},
            move |_, (), window, _| {
                window.on_mouse_event(move |event: &TouchDragEvent, phase, _, cx| {
                    if phase.capture() && event.phase == TouchPhase::Started {
                        touch_start.set(Some(cx.background_executor().now()));
                    }
                });
            },
        )
        .absolute();
        let enabled = armed(opened_at, cx.background_executor().now());
        let mut confirm_label =
            button_label(&theme, styles.confirm, &spec.confirm_label, enabled).child(touch_probe);
        if !enabled {
            confirm_label = confirm_label.opacity(UNARMED_OPACITY);
        }
        let confirm = mcx
            .focusable(
                CONFIRM_SUFFIX,
                A11y::new(FocusRole::Button, spec.confirm_label.clone()),
                confirm_label,
            )
            .pointer_activation(
                move |window, cx| {
                    if !window.last_input_was_touch() {
                        press.set(Some(cx.background_executor().now()));
                    }
                },
                move |event, window, cx| {
                    let started = if window.last_input_was_touch() {
                        touch_end.take()
                    } else {
                        release.take()
                    };
                    let can_confirm = started.is_some_and(|at| armed(opened_at, at));
                    let accepted = match event {
                        ClickEvent::Mouse(event) => {
                            event.down.click_count == 1 && event.up.click_count == 1 && can_confirm
                        }
                        ClickEvent::Touch(event) => {
                            event.tap_count == 1 && !event.long_press && can_confirm
                        }
                        ClickEvent::Keyboard(_) => false,
                    };
                    if accepted {
                        pointer_confirm(true, window, cx);
                    }
                },
            )
            .on_activate(move |window, cx| {
                if armed(opened_at, cx.background_executor().now()) {
                    on_confirm(true, window, cx);
                }
            })
            .build(focus, window, cx);

        dialog_body(
            &theme,
            None,
            &spec.title,
            &spec.body,
            spec.details.as_deref(),
            vec![cancel, confirm],
        )
    })
}

/// The content of an alert; `on_result` receives `true` when OK is activated.
pub(crate) fn alert_content(spec: AlertSpec, on_result: ResultFn) -> ContentFn {
    Rc::new(move |mcx, focus, window, cx| {
        let theme = Theme::global(cx).clone();

        let on_ok = on_result.clone();
        let ok = mcx
            .focusable(
                OK_SUFFIX,
                A11y::new(FocusRole::Button, spec.ok_label.clone()),
                button_label(&theme, ButtonVariant::Primary, &spec.ok_label, true),
            )
            .on_activate(move |window, cx| on_ok(true, window, cx))
            .build(focus, window, cx);

        dialog_body(
            &theme,
            Some(spec.severity),
            &spec.title,
            &spec.body,
            None,
            vec![ok],
        )
    })
}

/// A button face: the styled, centred label that a focus target wraps.
fn button_label(
    theme: &Theme,
    variant: ButtonVariant,
    label: &str,
    enabled: bool,
) -> gpui::Stateful<gpui::Div> {
    button(theme, variant, ButtonSize::Regular).apply(
        div()
            .id("button-face")
            .flex()
            .items_center()
            .justify_center()
            .child(label.to_owned()),
        enabled,
    )
}

/// The title (with a severity icon when given), the body and the right-aligned button row.
fn dialog_body(
    theme: &Theme,
    severity: Option<Severity>,
    title: &str,
    body: &str,
    details: Option<&str>,
    buttons: Vec<gpui::AnyElement>,
) -> gpui::AnyElement {
    let mut title_style = text(theme, TextRole::Heading);
    if let Some(severity) = severity {
        title_style.color = tone(theme, severity_tone(severity)).foreground;
    }
    // Untrusted text is clipped to its own box, so stray glyphs cannot paint over the buttons.
    let heading = title_style.apply(
        div()
            .flex()
            .items_center()
            .gap(theme.spacing(BUTTON_GAP))
            .overflow_hidden(),
    );
    let heading = match severity {
        Some(severity) => heading.child(
            severity_icon(severity)
                .element()
                .size(theme.scaled(IconSize::Md.logical()))
                .text_color(title_style.color),
        ),
        None => heading,
    }
    .child(title.to_owned());

    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(GAP))
        .child(heading)
        .child(text(theme, TextRole::Muted).apply(div().overflow_hidden().child(body.to_owned())))
        .children(details.map(|details| {
            text(theme, TextRole::Body).apply(div().overflow_hidden().child(details.to_owned()))
        }))
        .child(
            div()
                .flex()
                .flex_row()
                .justify_end()
                .gap(theme.spacing(BUTTON_GAP))
                .children(buttons),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests;
