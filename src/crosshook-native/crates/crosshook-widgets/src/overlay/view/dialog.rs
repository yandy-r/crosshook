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

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    div, App, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, Styled as _,
    Window,
};

use crate::focus::{A11y, Role as FocusRole};
use crate::overlay::model::{DialogRole, DismissPolicy, Severity};
use crate::overlay::view::modal::{ContentFn, ModalSpec};
use crate::overlay::view::toast::{severity_icon, severity_tone};
use crate::text::{one_line, sanitize};
use crate::theme::styles::{button, text, tone, ButtonSize, ButtonVariant, IconSize, TextRole};
use crate::theme::Theme;

/// How long after a confirm opens before its Confirm button responds.
pub const CONFIRM_ARM_DELAY: Duration = Duration::from_millis(400);

/// The most characters of a dialog title.
pub const MAX_TITLE_CHARS: usize = 120;

/// The most characters of a dialog body.
pub const MAX_BODY_CHARS: usize = 600;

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

type ResultFn = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// The content of a confirm opened at `opened_at` (read from the executor clock); `on_result`
/// receives `true` only when an armed Confirm is activated, and `false` when Cancel is.
pub(crate) fn confirm_content(
    spec: ConfirmSpec,
    opened_at: Instant,
    on_result: ResultFn,
) -> ContentFn {
    Rc::new(move |mcx, focus, window, cx| {
        let theme = Theme::global(cx).clone();
        let styles = buttons(&spec);

        let on_cancel = on_result.clone();
        let cancel = mcx
            .focusable(
                CANCEL_SUFFIX,
                A11y::new(FocusRole::Button, spec.cancel_label.clone()),
                button_label(&theme, styles.cancel, &spec.cancel_label),
            )
            .on_activate(move |window, cx| on_cancel(false, window, cx))
            .build(focus, window, cx);

        let on_confirm = on_result.clone();
        let confirm_label = {
            // A press that is part of a double click never reaches Confirm: the opener's second
            // click lands here as `click_count > 1`.
            button_label(&theme, styles.confirm, &spec.confirm_label).on_mouse_down(
                MouseButton::Left,
                |event, _, cx| {
                    if event.click_count > 1 {
                        cx.stop_propagation();
                    }
                },
            )
        };
        let confirm = mcx
            .focusable(
                CONFIRM_SUFFIX,
                A11y::new(FocusRole::Button, spec.confirm_label.clone()),
                confirm_label,
            )
            .on_activate(move |window, cx| {
                if armed(opened_at, cx.background_executor().now()) {
                    on_confirm(true, window, cx);
                }
            })
            .build(focus, window, cx);

        dialog_body(&theme, None, &spec.title, &spec.body, vec![cancel, confirm])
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
                button_label(&theme, ButtonVariant::Primary, &spec.ok_label),
            )
            .on_activate(move |window, cx| on_ok(true, window, cx))
            .build(focus, window, cx);

        dialog_body(
            &theme,
            Some(spec.severity),
            &spec.title,
            &spec.body,
            vec![ok],
        )
    })
}

/// A button face: the styled, centred label that a focus target wraps.
fn button_label(theme: &Theme, variant: ButtonVariant, label: &str) -> gpui::Div {
    button(theme, variant, ButtonSize::Regular).apply(
        div()
            .flex()
            .items_center()
            .justify_center()
            .child(label.to_owned()),
    )
}

/// The title (with a severity icon when given), the body and the right-aligned button row.
fn dialog_body(
    theme: &Theme,
    severity: Option<Severity>,
    title: &str,
    body: &str,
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
mod tests {
    use super::*;
    use crate::overlay::view::modal::DEFAULT_MODAL_LABEL;

    #[test]
    fn fields_set_directly_are_sanitized_again_at_the_boundary() {
        let mut confirm = ConfirmSpec::new("Delete", "Sure?");
        confirm.title = "evil\u{202E}gpj.exe\nline".to_owned();
        confirm.confirm_label = "\u{200B}".to_owned();
        let confirm = confirm.sanitized();
        assert_eq!(confirm.title, "evil gpj.exe line");
        assert_eq!(confirm.confirm_label, DEFAULT_CONFIRM_LABEL);

        let mut alert = AlertSpec::new("Saved", "Done");
        alert.body = "a\tb\r\nc".to_owned();
        assert_eq!(alert.sanitized().body, "a b c");
    }

    #[test]
    fn a_dialog_is_described_by_its_body() {
        let spec = ConfirmSpec::destructive("Delete profile", "This cannot be undone.", "Delete");
        assert_eq!(
            spec.modal_spec().description.as_deref(),
            Some("This cannot be undone.")
        );
        let alert = AlertSpec::new("Saved", "Done").modal_spec();
        assert_eq!(alert.description.as_deref(), Some("Done"));
    }

    #[test]
    fn a_modal_label_is_flattened_with_a_placeholder() {
        assert_eq!(ModalSpec::new("Two\nlines").label.as_ref(), "Two lines");
        assert_eq!(
            ModalSpec::new("\u{202E}").label.as_ref(),
            DEFAULT_MODAL_LABEL
        );
        let mut spec = ModalSpec::new("Ok");
        spec.label = "\u{2066}".into();
        assert_eq!(spec.sanitized().label.as_ref(), DEFAULT_MODAL_LABEL);
    }

    #[test]
    fn a_destructive_confirm_is_a_danger_alert_dialog_focused_on_cancel() {
        let spec = ConfirmSpec::destructive("Delete profile", "This cannot be undone.", "Delete");
        let b = buttons(&spec);
        assert_eq!(b.cancel, ButtonVariant::Secondary);
        assert_eq!(b.confirm, ButtonVariant::Danger);
        assert_eq!(b.initial, "cancel");
        assert_eq!(b.role, DialogRole::AlertDialog);
    }

    #[test]
    fn a_plain_confirm_is_a_primary_dialog_focused_on_cancel() {
        let b = buttons(&ConfirmSpec::new("Apply", "Apply the change?"));
        assert_eq!(b.cancel, ButtonVariant::Secondary);
        assert_eq!(b.confirm, ButtonVariant::Primary);
        assert_eq!(b.initial, "cancel");
        assert_eq!(b.role, DialogRole::Dialog);
    }

    #[test]
    fn confirm_arms_at_exactly_the_delay() {
        let opened = Instant::now();
        assert!(!armed(opened, opened), "not armed at once");
        assert!(
            !armed(opened, opened + Duration::from_millis(399)),
            "not armed at 399 ms"
        );
        assert!(
            armed(opened, opened + Duration::from_millis(400)),
            "armed at 400 ms"
        );
        assert!(armed(opened, opened + Duration::from_secs(10)));
    }

    #[test]
    fn a_clock_before_the_open_time_is_not_armed() {
        let now = Instant::now();
        let opened = now + Duration::from_secs(1);
        assert!(!armed(opened, now), "saturates instead of panicking");
    }

    #[test]
    fn specs_are_flattened_to_one_line_without_bidi_overrides() {
        let confirm =
            ConfirmSpec::destructive("De\u{202E}lete\nit", "line one\nline\ttwo", "Go\u{202E}");
        assert_eq!(confirm.title, "De lete it");
        assert_eq!(confirm.body, "line one line two");
        assert_eq!(confirm.confirm_label, "Go");

        let alert = AlertSpec::new("A\u{202E}B\nC", "x\r\ny");
        assert_eq!(alert.title, "A B C");
        assert_eq!(alert.body, "x y");
    }

    #[test]
    fn long_text_is_bounded() {
        let confirm = ConfirmSpec::new(&"t".repeat(500), &"b".repeat(5000))
            .confirm_label(&"c".repeat(500))
            .cancel_label(&"n".repeat(500));
        assert_eq!(confirm.title.chars().count(), MAX_TITLE_CHARS + 1);
        assert_eq!(confirm.body.chars().count(), MAX_BODY_CHARS + 1);
        assert_eq!(confirm.confirm_label.chars().count(), MAX_LABEL_CHARS + 1);
        assert_eq!(confirm.cancel_label.chars().count(), MAX_LABEL_CHARS + 1);
    }

    #[test]
    fn labels_default_and_empty_labels_fall_back_to_the_default() {
        let confirm = ConfirmSpec::new("t", "b");
        assert_eq!(confirm.confirm_label, "Confirm");
        assert_eq!(confirm.cancel_label, "Cancel");
        assert!(!confirm.destructive);

        let blank = confirm.confirm_label(" \n\u{202E} ").cancel_label("");
        assert_eq!(blank.confirm_label, "Confirm");
        assert_eq!(blank.cancel_label, "Cancel");

        let custom = ConfirmSpec::new("t", "b")
            .confirm_label("Apply")
            .cancel_label("Keep");
        assert_eq!(custom.confirm_label, "Apply");
        assert_eq!(custom.cancel_label, "Keep");

        let alert = AlertSpec::new("t", "b");
        assert_eq!(alert.ok_label, "OK");
        assert_eq!(alert.severity, Severity::Info);
        assert_eq!(alert.severity(Severity::Error).severity, Severity::Error);
    }

    #[test]
    fn a_confirm_modal_opens_on_cancel_and_ignores_outside_clicks() {
        let spec = ConfirmSpec::destructive("Delete", "Sure?", "Delete").modal_spec();
        assert_eq!(spec.label.as_ref(), "Delete");
        assert_eq!(spec.role, DialogRole::AlertDialog);
        assert_eq!(spec.dismiss, DismissPolicy::DIALOG);
        assert_eq!(spec.initial_focus.as_deref(), Some("cancel"));

        let plain = ConfirmSpec::new("Apply", "Sure?").modal_spec();
        assert_eq!(plain.role, DialogRole::Dialog);
        assert_eq!(plain.initial_focus.as_deref(), Some("cancel"));
    }

    #[test]
    fn an_alert_modal_is_an_alert_dialog_focused_on_ok() {
        let spec = AlertSpec::new("Failed", "It broke.").modal_spec();
        assert_eq!(spec.label.as_ref(), "Failed");
        assert_eq!(spec.role, DialogRole::AlertDialog);
        assert_eq!(spec.dismiss, DismissPolicy::DIALOG);
        assert_eq!(spec.initial_focus.as_deref(), Some("ok"));
    }
}
