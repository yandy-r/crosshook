//! The Review & Save stage body (Classic `WizardReviewSummary.tsx`): the required fields with
//! their Ready / Missing badges, the system checks (cached snapshot first, then the live probe),
//! and the host tools ([`super::checklist`]).
//!
//! Every required row is focusable, so the missing list is reachable by keyboard and controller
//! and a screen reader reads each as `<field>: Ready` or `<field>: Missing`. A failed probe
//! never blocks saving: the checks show as not available, or as the last saved results with a
//! stale note, and Retry runs the probe again.

use std::rc::Rc;

use crosshook_view_model::onboarding::{
    severity_badge, summary_line, BadgeTone, ReadinessCheck, ReadinessSnapshot, ReadinessView,
    RequiredField, RUN_CHECKS_HINT,
};
use crosshook_widgets::focus::{A11y, FocusLayer, Role};
use crosshook_widgets::overlay::{ModalCx, Overlays};
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{self, ButtonVariant, SurfaceKind, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, AnyElement, App, Hsla, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Styled as _, Window,
};

use super::checklist;
use crate::platform::clipboard::Clipboard;
use crate::platform::links::ExternalLinks;
use crate::screens::profiles::dialogs;

/// Section headings.
pub const REQUIRED_FIELDS_TITLE: &str = "Required Fields";
pub const SYSTEM_CHECKS_TITLE: &str = "System Checks";
/// Shown when no snapshot exists and the probe could not run.
pub const CHECKS_UNAVAILABLE: &str =
    "System checks are not available. You can still save the profile.";
/// Classic's closing tip.
pub const TIP: &str = "Tip: Save now, or jump back to any step using Back.";
/// The Retry button's focus suffix.
pub const RETRY: &str = "retry";

/// Longest check message or error line drawn.
const MAX_LINE: usize = 240;

/// What the review stage's actions need from outside the modal.
#[derive(Clone)]
pub(super) struct Env {
    pub overlays: Overlays,
    pub clipboard: Rc<dyn Clipboard>,
    pub links: Rc<dyn ExternalLinks>,
    /// Run the probe again (Retry).
    pub retry: Rc<dyn Fn(&mut Window, &mut App)>,
    /// Open or close a tool's Install help (the tool id).
    pub toggle_help: Rc<dyn Fn(String, &mut Window, &mut App)>,
}

/// An owned copy of what the stage draws, taken once per frame so the drawing code can hold
/// `&mut App`.
pub(super) struct Data {
    pub fields: Vec<RequiredField>,
    pub snapshot: Option<ReadinessSnapshot>,
    pub stale_note: Option<&'static str>,
    pub error: Option<String>,
    pub expanded: Option<String>,
}

impl Data {
    pub(super) fn new(
        fields: Vec<RequiredField>,
        readiness: &ReadinessView<'_>,
        expanded: Option<&str>,
    ) -> Self {
        Self {
            fields,
            snapshot: readiness.snapshot.cloned(),
            stale_note: readiness.stale_note,
            error: readiness.error.map(str::to_owned),
            expanded: expanded.map(str::to_owned),
        }
    }
}

/// The theme colour of a badge tone.
pub(super) fn tone_color(theme: &Theme, tone: BadgeTone) -> Hsla {
    theme.color(match tone {
        BadgeTone::Danger => ColorToken::Danger,
        BadgeTone::Warning => ColorToken::Warning,
        BadgeTone::Info => ColorToken::Info,
        BadgeTone::Success => ColorToken::Success,
    })
}

/// The focus suffix of a required-field row.
pub fn field_suffix(id: &str) -> String {
    format!("field.{id}")
}

/// A required row's accessible name: `<label>: Ready` or `<label>: Missing`.
pub fn field_name(field: &RequiredField) -> String {
    format!("{}: {}", field.label, field.status_label())
}

/// The stage body.
pub(super) fn review(
    data: &Data,
    env: &Env,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let required = required_fields(data, &theme, mcx, focus, window, cx);
    let checks = system_checks(data, env, &theme, mcx, focus, window, cx);
    let tools = data.snapshot.as_ref().and_then(|snapshot| {
        checklist::tools_section(
            snapshot,
            data.expanded.as_deref(),
            env,
            mcx,
            focus,
            window,
            cx,
        )
    });
    div()
        .debug_selector(|| "onboarding.review".into())
        .flex()
        .flex_col()
        .gap(theme.spacing(16.0))
        .child(required)
        .child(checks)
        .children(tools)
        .child(dialogs::paragraph(&theme, TIP))
        .into_any_element()
}

fn required_fields(
    data: &Data,
    theme: &Theme,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let total = data.fields.len();
    let rows = data.fields.iter().enumerate().map(|(index, field)| {
        let glyph = div()
            .text_color(theme.color(if field.satisfied {
                ColorToken::Success
            } else {
                ColorToken::Danger
            }))
            .child(field.glyph());
        let row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(theme.spacing(8.0))
            .px(theme.spacing(4.0))
            .child(glyph)
            .child(field.label);
        mcx.focusable(
            &field_suffix(field.id),
            A11y::new(Role::ListItem, field_name(field)).position(index + 1, total),
            row,
        )
        .build(focus, window, cx)
    });
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(4.0))
        .child(
            styles::text(theme, TextRole::Heading)
                .apply(div())
                .child(REQUIRED_FIELDS_TITLE),
        )
        .children(rows)
        .into_any_element()
}

fn system_checks(
    data: &Data,
    env: &Env,
    theme: &Theme,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let mut block = div().flex().flex_col().gap(theme.spacing(6.0)).child(
        styles::text(theme, TextRole::Heading)
            .apply(div())
            .child(SYSTEM_CHECKS_TITLE),
    );
    let mut notes = Vec::new();
    match &data.snapshot {
        Some(snapshot) => {
            block = block.child(
                styles::text(theme, TextRole::Body)
                    .apply(div())
                    .child(summary_line(snapshot)),
            );
            block = block.children(
                snapshot
                    .checks
                    .iter()
                    .enumerate()
                    .map(|(index, check)| check_row(check, index, theme)),
            );
        }
        None if data.error.is_some() => {
            block = block.child(dialogs::paragraph(theme, CHECKS_UNAVAILABLE));
        }
        None => block = block.child(dialogs::paragraph(theme, RUN_CHECKS_HINT)),
    }
    if let Some(note) = data.stale_note {
        notes.push(note.to_owned());
    }
    if let Some(error) = data.error.as_deref() {
        notes.push(one_line(error, MAX_LINE));
    }
    if !notes.is_empty() {
        let retry = env.retry.clone();
        block = block.child(
            styles::surface(theme, SurfaceKind::Inset)
                .apply(div())
                .debug_selector(|| "onboarding.checks-note".into())
                .p(theme.spacing(12.0))
                .flex()
                .flex_col()
                .gap(theme.spacing(8.0))
                .children(notes.into_iter().map(|note| {
                    styles::text(theme, TextRole::Muted)
                        .apply(div().overflow_hidden())
                        .child(note)
                }))
                .child(dialogs::button(
                    mcx,
                    focus,
                    RETRY,
                    "Retry",
                    ButtonVariant::Secondary,
                    true,
                    move |window, cx| retry(window, cx),
                    window,
                    cx,
                )),
        );
    }
    block.into_any_element()
}

fn check_row(check: &ReadinessCheck, index: usize, theme: &Theme) -> AnyElement {
    let (glyph, tone) = severity_badge(check.severity);
    let mut text = div()
        .flex()
        .flex_col()
        .child(one_line(&check.message, MAX_LINE));
    if let Some(remediation) = check
        .remediation
        .as_deref()
        .map(|text| one_line(text, MAX_LINE))
        .filter(|text| !text.is_empty())
    {
        text = text.child(dialogs::paragraph(theme, remediation));
    }
    div()
        .debug_selector(|| format!("onboarding.check.{index}"))
        .flex()
        .flex_row()
        .items_start()
        .gap(theme.spacing(8.0))
        .child(div().text_color(tone_color(theme, tone)).child(glyph))
        .child(text)
        .into_any_element()
}
