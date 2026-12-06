//! The smart suggestions of the ProtonDB card: the catalog and environment suggestions not
//! dismissed, with Enable / Apply / Overwrite and Dismiss.
//!
//! Parity oracle: the "Smart Suggestions" block of `ProtonDbLookupCard.tsx`.

use crosshook_view_model::launch::options::protondb::{
    Acceptance, SuggestionStatus, SMART_STALE, SMART_TITLE,
};
use gpui::{
    div, AnyElement, App, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Styled as _, Window,
};

use super::{ProtonDbCard, LINE_MAX};
use crate::focus::FocusLayer;
use crate::parts::{alert_line, banner, button, code_line, pill, text_line};
use crate::text::one_line;
use crate::theme::styles::{ButtonVariant, TextRole, Tone};
use crate::theme::Theme;

/// What [`ProtonDbCard::suggestion`] draws for one smart suggestion.
struct Suggestion<'a> {
    /// The element and focus id, relative to the card's prefix (`smart.env.0`).
    id: String,
    /// The suggestion's text (a plain line or a code line).
    label: AnyElement,
    status: SuggestionStatus,
    note: String,
    /// The accept button's label and what it accepts; `None` draws no button.
    accept: Option<(&'static str, Acceptance)>,
    /// The key `on_dismiss` is called with.
    dismiss_key: &'a str,
}

/// "N report(s)".
fn reports(n: u32) -> String {
    format!("{n} report{}", if n == 1 { "" } else { "s" })
}

impl ProtonDbCard<'_> {
    /// "Smart Suggestions": `None` without a suggestion to show, and in lookup-only use (neither
    /// `on_accept` nor `on_dismiss`), where a suggestion has nothing to act on.
    pub(super) fn smart_suggestions(
        &self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        if self.on_accept.is_none() && self.on_dismiss.is_none() {
            return None;
        }
        let set = self.state.suggestions()?;
        let (catalog, env_vars) = (set.visible_catalog(), set.visible_env_vars());
        if catalog.is_empty() && env_vars.is_empty() {
            return None;
        }
        let mut parts: Vec<AnyElement> =
            vec![text_line(theme, TextRole::Heading, SMART_TITLE).into_any_element()];
        if set.is_stale {
            parts.push(banner(
                theme,
                self.id("smart.stale"),
                SMART_STALE,
                Tone::Warning,
            ));
        }
        if let Some(error) = self.state.accept_error() {
            parts.push(alert_line(
                theme,
                self.id("smart.error"),
                &one_line(error, LINE_MAX),
                cx,
            ));
        }
        for (row, item) in catalog.iter().enumerate() {
            let label = text_line(theme, TextRole::Body, &one_line(&item.label, LINE_MAX));
            let enable = (item.status == SuggestionStatus::New).then(|| {
                (
                    "Enable",
                    Acceptance::Catalog {
                        entry_id: item.entry_id.clone(),
                    },
                )
            });
            parts.push(self.suggestion(
                Suggestion {
                    id: format!("smart.catalog.{row}"),
                    label: label.into_any_element(),
                    status: item.status,
                    note: format!(
                        "{} • {}",
                        one_line(&item.description, LINE_MAX),
                        reports(item.supporting_report_count)
                    ),
                    accept: enable,
                    dismiss_key: &item.entry_id,
                },
                theme,
                focus,
                window,
                cx,
            ));
        }
        for (row, item) in env_vars.iter().enumerate() {
            let id = format!("smart.env.{row}");
            let code = code_line(
                theme,
                self.id(&format!("{id}.code")),
                &format!("{}={}", item.key, item.value),
            );
            let accept = match item.status {
                SuggestionStatus::New => Some("Apply"),
                SuggestionStatus::Conflict => Some("Overwrite"),
                SuggestionStatus::AlreadyApplied | SuggestionStatus::Dismissed => None,
            }
            .map(|label| {
                (
                    label,
                    Acceptance::EnvVar {
                        key: item.key.clone(),
                        value: item.value.clone(),
                    },
                )
            });
            parts.push(self.suggestion(
                Suggestion {
                    id,
                    label: code,
                    status: item.status,
                    note: reports(item.supporting_report_count),
                    accept,
                    dismiss_key: &item.key,
                },
                theme,
                focus,
                window,
                cx,
            ));
        }
        Some(
            div()
                .id(self.id("smart"))
                .flex()
                .flex_col()
                .gap(theme.spacing(8.0))
                .children(parts)
                .into_any_element(),
        )
    }

    /// One suggestion, catalog or variable: its label with a status pill, its note, and its
    /// Enable / Apply / Overwrite and Dismiss buttons.
    fn suggestion(
        &self,
        suggestion: Suggestion<'_>,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let Suggestion {
            id,
            label,
            status,
            note,
            accept,
            dismiss_key,
        } = suggestion;
        let mut actions: Vec<AnyElement> = Vec::new();
        if let Some((text, acceptance)) = accept {
            actions.extend(self.accept_button(text, acceptance, &id, theme, focus, window, cx));
        }
        actions.extend(self.dismiss_button(dismiss_key, &id, theme, focus, window, cx));
        let mut label_row = div()
            .flex()
            .items_center()
            .gap(theme.spacing(8.0))
            .child(label);
        let badge = match status {
            SuggestionStatus::AlreadyApplied => Some(("applied", "✓ Applied", Tone::Success)),
            SuggestionStatus::Conflict => Some(("conflict", "⚠ Conflict", Tone::Warning)),
            SuggestionStatus::New | SuggestionStatus::Dismissed => None,
        };
        if let Some((suffix, text, tone)) = badge {
            label_row = label_row.child(pill(
                theme,
                self.id(&format!("{id}.{suffix}")),
                text,
                tone,
                cx,
            ));
        }
        suggestion_row(
            theme,
            self.id(&id),
            label_row.into_any_element(),
            &note,
            actions,
        )
    }

    /// The Enable / Apply / Overwrite button of a suggestion; `None` without `on_accept`.
    /// Inert while an accept runs or the profile cannot be edited.
    fn accept_button(
        &self,
        label: &'static str,
        acceptance: Acceptance,
        id: &str,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let on_accept = self.on_accept.clone()?;
        Some(button(
            theme,
            self.focus_id(&format!("{id}.accept")),
            label,
            ButtonVariant::Primary,
            self.editable && !self.state.accept_pending(),
            move |window, cx| on_accept(acceptance.clone(), window, cx),
            focus,
            window,
            cx,
        ))
    }

    /// The Dismiss button of suggestion `key`; `None` without `on_dismiss`.
    fn dismiss_button(
        &self,
        key: &str,
        id: &str,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let on_dismiss = self.on_dismiss.clone()?;
        let key = key.to_owned();
        Some(button(
            theme,
            self.focus_id(&format!("{id}.dismiss")),
            "Dismiss",
            ButtonVariant::Secondary,
            true,
            move |window, cx| on_dismiss(&key, window, cx),
            focus,
            window,
            cx,
        ))
    }
}

/// One suggestion: its label row, its note and its actions.
fn suggestion_row(
    theme: &Theme,
    id: gpui::SharedString,
    label: AnyElement,
    note: &str,
    actions: Vec<AnyElement>,
) -> AnyElement {
    let row = div()
        .id(id)
        .flex()
        .flex_col()
        .gap(theme.spacing(2.0))
        .child(label)
        .child(text_line(theme, TextRole::Caption, note));
    if actions.is_empty() {
        return row.into_any_element();
    }
    row.child(div().flex().gap(theme.spacing(8.0)).children(actions))
        .into_any_element()
}
