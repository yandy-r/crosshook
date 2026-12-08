//! The Review & Save stage body (Classic `OnboardingReviewStageBody.tsx`): the launch preset
//! picker and custom environment variables ([`super::launch`]), then (Classic
//! `WizardReviewSummary.tsx`) the required fields with
//! their Ready / Missing badges, the system checks (cached snapshot first, then the live probe),
//! the host tools ([`super::checklist`]) and the umu and Steam Deck guidance
//! ([`super::guidance`]).
//!
//! Every required row is focusable, so the missing list is reachable by keyboard and controller
//! and a screen reader reads each as `<field>: Ready` or `<field>: Missing`; the rows are one
//! list. Activating a missing row jumps to the stage that owns the field and focuses it. A
//! failed probe never blocks saving: the checks show as not available, or as the last saved
//! results with a stale note, and Retry runs the probe again.

use std::rc::Rc;

use crosshook_view_model::nags::NagId;
use crosshook_view_model::onboarding::{RequiredField, RUN_CHECKS_HINT};
use crosshook_view_model::profile::editor::ProfileField;
use crosshook_widgets::focus::{A11y, FocusLayer, Role};
use crosshook_widgets::icons::Icon;
use crosshook_widgets::overlay::{ModalCx, Overlays};
use crosshook_widgets::theme::styles::{self, ButtonVariant, IconSize, SurfaceKind, TextRole};
use crosshook_widgets::theme::{ColorToken, TextSize, Theme};
use gpui::{
    div, AnyElement, App, InteractiveElement as _, IntoElement as _, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window,
};

use super::display::{more_not_shown, CheckLine, ReadinessDisplay};
use super::{checklist, guidance};
use crate::platform::clipboard::Clipboard;
use crate::platform::links::ExternalLinks;
use crate::screens::profiles::dialogs;

/// Section headings.
const REQUIRED_FIELDS_TITLE: &str = "Required Fields";
const SYSTEM_CHECKS_TITLE: &str = "System Checks";
/// Shown when no snapshot exists and the probe could not run.
const CHECKS_UNAVAILABLE: &str = "System checks are not available. You can still save the profile.";
/// Shown while the first probe runs and there is nothing else to show.
pub const CHECKING_HINT: &str = "Checking your system...";
/// Marks a shown snapshot while a probe refreshes it.
pub const UPDATING_MARKER: &str = "Updating...";
/// Classic's closing tip.
const TIP: &str = "Tip: Save now, or jump back to any step using Back.";
/// The Retry button's focus suffix.
pub const RETRY: &str = "retry";
/// The required list's accessible name.
const REQUIRED_LIST_LABEL: &str = "Required fields";
/// The required list's key in the accessibility snapshot tests read.
const REQUIRED_LIST_KEY: &str = "onboarding.required";

/// What the review stage's actions need from outside the modal.
#[derive(Clone)]
pub(super) struct Env {
    pub overlays: Overlays,
    pub clipboard: Rc<dyn Clipboard>,
    pub links: Rc<dyn ExternalLinks>,
    /// Run the probe again (Retry).
    pub retry: Rc<dyn Fn(&mut Window, &mut App)>,
    /// Open or close the Install help of the tool drawn at an index, with that tool's id.
    pub toggle_help: Rc<dyn Fn(usize, String, &mut Window, &mut App)>,
    /// Open the new profile again after the editor failed to.
    pub retry_load: Rc<dyn Fn(&mut Window, &mut App)>,
    /// Go to the stage that owns a field and focus it.
    pub show_field: Rc<dyn Fn(ProfileField, &mut Window, &mut App)>,
    /// Dismiss a reminder through the shared nag board.
    pub dismiss: Rc<dyn Fn(NagId, &mut Window, &mut App)>,
    /// Send an edit of the launch draft (the preset picker).
    pub launch: super::launch::LaunchFn,
    /// The environment table's rows after an edit.
    pub env_rows: super::launch::EnvRowsFn,
}

/// What the stage draws this frame: the required rows (cheap, from the draft) and the shared
/// readiness display model, which is rebuilt only when the readiness view changes.
pub(super) struct Data {
    pub fields: Vec<RequiredField>,
    pub display: Rc<ReadinessDisplay>,
    /// The tool whose Install help is open: its row index and id.
    pub expanded: Option<(usize, String)>,
    /// Which reminders the shared nag board has dismissed.
    pub dismissals: super::nags::Dismissals,
    /// The preset picker and the custom environment variables.
    pub launch: super::launch::Rows,
}

/// The theme colour of a badge tone.
/// The status mark of a badge tone, drawn from the embedded icon set: the
/// embedded fonts lack Classic's text marks (check, crosses, info), which
/// would fall back to a system font (YAN-2794, YAN-3038).
pub(super) fn tone_mark(
    theme: &Theme,
    tone: crosshook_view_model::onboarding::BadgeTone,
) -> AnyElement {
    use crosshook_view_model::onboarding::BadgeTone;
    let (icon, color) = match tone {
        BadgeTone::Danger => (Icon::X, ColorToken::Danger),
        BadgeTone::Warning => (Icon::TriangleAlert, ColorToken::Warning),
        BadgeTone::Info => (Icon::Info, ColorToken::Info),
        BadgeTone::Success => (Icon::Check, ColorToken::Success),
    };
    div()
        .flex_none()
        .flex()
        .items_center()
        // One body line tall (gpui's default line height), so the mark sits on the first line.
        .h(theme.text_size(TextSize::Base) * 1.618)
        .child(styles::icon(theme, icon, IconSize::Sm, color))
        .into_any_element()
}

/// The "N more not shown" line under a capped list; `selector` is its debug selector.
pub(super) fn more_line(theme: &Theme, hidden: usize, selector: &'static str) -> AnyElement {
    div()
        .debug_selector(move || selector.into())
        .child(dialogs::paragraph(theme, more_not_shown(hidden)))
        .into_any_element()
}

/// The focus suffix of a required-field row.
fn field_suffix(id: &str) -> String {
    format!("field.{id}")
}

/// A required row's accessible name: `<label>: Ready` or `<label>: Missing`.
fn field_name(field: &RequiredField) -> String {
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
    let display = &*data.display;
    // Classic's order: the preset picker and the environment variables, then the summary.
    let launch = super::launch::sections(
        &data.launch,
        &env.launch,
        &env.env_rows,
        &theme,
        mcx,
        focus,
        window,
        cx,
    );
    let required = required_fields(data, env, &theme, mcx, focus, window, cx);
    let checks = system_checks(display, env, &theme, mcx, focus, window, cx);
    let tools = checklist::tools_section(
        display,
        data.expanded.as_ref(),
        &data.dismissals,
        env,
        &theme,
        mcx,
        focus,
        window,
        cx,
    );
    let dismissals = &data.dismissals;
    let umu = display.umu.as_ref().filter(|_| !dismissals.umu).map(|umu| {
        guidance::umu(
            umu,
            dismissals.dismissible,
            env,
            &theme,
            mcx,
            focus,
            window,
            cx,
        )
    });
    let deck = display
        .deck
        .as_ref()
        .filter(|_| !dismissals.deck)
        .map(|deck| {
            guidance::deck(
                deck,
                dismissals.dismissible,
                env,
                &theme,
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
        .child(launch)
        .child(required)
        .child(checks)
        .children(tools)
        .children(umu)
        .children(deck)
        .child(dialogs::paragraph(&theme, TIP))
        .into_any_element()
}

fn required_fields(
    data: &Data,
    env: &Env,
    theme: &Theme,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let total = data.fields.len();
    let rows = data.fields.iter().enumerate().map(|(index, field)| {
        let glyph = tone_mark(
            theme,
            if field.satisfied {
                crosshook_view_model::onboarding::BadgeTone::Success
            } else {
                crosshook_view_model::onboarding::BadgeTone::Danger
            },
        );
        let row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(theme.spacing(8.0))
            .px(theme.spacing(4.0))
            .child(glyph)
            .child(field.label);
        let mut row = mcx.focusable(
            &field_suffix(field.id),
            A11y::new(Role::ListItem, field_name(field)).position(index + 1, total),
            row,
        );
        if !field.satisfied {
            let (show, target) = (env.show_field.clone(), field.field);
            row = row.on_activate(move |window, cx| show(target, window, cx));
        }
        row.build(focus, window, cx)
    });
    let list = div()
        .id(REQUIRED_LIST_KEY)
        .role(gpui::Role::List)
        .aria_label(REQUIRED_LIST_LABEL)
        .flex()
        .flex_col()
        .gap(theme.spacing(4.0))
        .children(rows);
    #[cfg(any(test, feature = "test-support"))]
    crosshook_widgets::a11y::snapshot::record_element(
        REQUIRED_LIST_KEY.to_owned(),
        None,
        &list,
        false,
        cx,
    );
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(4.0))
        .child(
            styles::text(theme, TextRole::Heading)
                .apply(div())
                .child(REQUIRED_FIELDS_TITLE),
        )
        .child(list)
        .into_any_element()
}

fn system_checks(
    display: &ReadinessDisplay,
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
    match (&display.summary, display.running, &display.error) {
        (Some(summary), running, _) => {
            block = block.child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(theme.spacing(8.0))
                    .child(
                        styles::text(theme, TextRole::Body)
                            .apply(div())
                            .child(summary.clone()),
                    )
                    .children(running.then(|| {
                        styles::text(theme, TextRole::Muted)
                            .apply(div())
                            .debug_selector(|| "onboarding.updating".into())
                            .child(UPDATING_MARKER)
                    })),
            );
            block = block.children(
                display
                    .checks
                    .iter()
                    .enumerate()
                    .map(|(index, check)| check_row(check, index, theme)),
            );
            if display.checks_hidden > 0 {
                block = block.child(more_line(
                    theme,
                    display.checks_hidden,
                    "onboarding.checks-more",
                ));
            }
        }
        (None, true, _) => {
            block = block.child(
                styles::text(theme, TextRole::Muted)
                    .apply(div())
                    .debug_selector(|| "onboarding.checking".into())
                    .child(CHECKING_HINT),
            );
        }
        (None, false, Some(_)) => {
            block = block.child(
                div()
                    .debug_selector(|| "onboarding.unavailable".into())
                    .child(dialogs::paragraph(theme, CHECKS_UNAVAILABLE)),
            );
        }
        (None, false, None) => {
            block = block.child(
                div()
                    .debug_selector(|| "onboarding.run-hint".into())
                    .child(dialogs::paragraph(theme, RUN_CHECKS_HINT)),
            );
        }
    }
    let notes: Vec<&str> = display
        .stale_note
        .into_iter()
        .chain(display.error.as_deref())
        .collect();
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
                        .child(note.to_owned())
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

fn check_row(check: &CheckLine, index: usize, theme: &Theme) -> AnyElement {
    // Shrinks below its content width, so long messages wrap in the modal.
    let mut text = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .child(check.message.clone());
    if let Some(remediation) = &check.remediation {
        text = text.child(dialogs::paragraph(theme, remediation.clone()));
    }
    div()
        .debug_selector(|| format!("onboarding.check.{index}"))
        .flex()
        .flex_row()
        .items_start()
        .gap(theme.spacing(8.0))
        .child(tone_mark(theme, check.tone))
        .child(text)
        .into_any_element()
}
