//! The ProtonDB card's overwrite confirmation and smart suggestions.
//!
//! Parity oracles: React `ProtonDbOverwriteConfirmation.tsx` and the
//! "Smart Suggestions" block of `ProtonDbLookupCard.tsx`.

use crosshook_view_model::launch::options::protondb::{
    Acceptance, OverwriteResolution, ProtonDbGuidance, SuggestionStatus, OVERWRITE_COPY,
    OVERWRITE_TITLE, SMART_STALE, SMART_TITLE,
};
use crosshook_widgets::focus::{FocusId, FocusLayer};
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{ButtonVariant, TextRole, Tone};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, Entity, InteractiveElement as _, IntoElement as _, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window,
};

use super::{code_line, LINE_MAX};
use crate::screens::launch::subtabs::protondb_card::{ProtonDbCard, PREFIX};
use crate::screens::launch::subtabs::section::{
    alert_line, banner, button, observed, pill, text_line,
};
use crate::screens::launch::subtabs::LaunchSubTabs;

/// "N report(s)".
fn reports(n: u32) -> String {
    format!("{n} report{}", if n == 1 { "" } else { "s" })
}

/// The confirmation of conflicting variables: per key "Keep current" or
/// "Use suggestion", then Cancel or "Apply selected changes".
pub(super) fn overwrite_confirmation(
    tabs: &Entity<LaunchSubTabs>,
    state: &ProtonDbGuidance,
    editable: bool,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let Some(pending) = state.pending_overwrite() else {
        return div().into_any_element();
    };
    let mut parts: Vec<AnyElement> = vec![
        text_line(theme, TextRole::Body, OVERWRITE_TITLE).into_any_element(),
        text_line(theme, TextRole::Muted, OVERWRITE_COPY).into_any_element(),
    ];
    for (row, conflict) in pending.conflicts.iter().enumerate() {
        let id = format!("{PREFIX}.overwrite.{row}");
        let resolution = pending
            .resolutions
            .get(&conflict.key)
            .copied()
            .unwrap_or_default();
        let choice = |label_on: &'static str,
                      label_off: &'static str,
                      value: OverwriteResolution,
                      variant: ButtonVariant,
                      suffix: &str,
                      focus: &mut FocusLayer,
                      window: &mut Window,
                      cx: &mut App| {
            let (tabs, key) = (tabs.downgrade(), conflict.key.clone());
            button(
                theme,
                FocusId::new(format!("{id}.{suffix}")),
                if resolution == value {
                    label_on
                } else {
                    label_off
                },
                variant,
                true,
                move |_, cx| {
                    let key = key.clone();
                    tabs.update(cx, |tabs, cx| tabs.protondb_resolve(&key, value, cx))
                        .ok();
                },
                focus,
                window,
                cx,
            )
        };
        let keep = choice(
            "Keeping current value",
            "Keep current",
            OverwriteResolution::KeepCurrent,
            ButtonVariant::Secondary,
            "keep",
            focus,
            window,
            cx,
        );
        let use_it = choice(
            "Using suggestion",
            "Use suggestion",
            OverwriteResolution::UseSuggestion,
            ButtonVariant::Primary,
            "use",
            focus,
            window,
            cx,
        );
        parts.push(
            div()
                .flex()
                .flex_col()
                .gap(theme.spacing(2.0))
                .child(code_line(theme, format!("{id}.key"), &conflict.key))
                .child(text_line(
                    theme,
                    TextRole::Muted,
                    &format!("Current: {}", one_line(&conflict.current, LINE_MAX)),
                ))
                .child(text_line(
                    theme,
                    TextRole::Muted,
                    &format!("Suggested: {}", one_line(&conflict.suggested, LINE_MAX)),
                ))
                .child(
                    div()
                        .flex()
                        .gap(theme.spacing(8.0))
                        .child(keep)
                        .child(use_it),
                )
                .into_any_element(),
        );
    }
    let cancel = {
        let tabs = tabs.downgrade();
        button(
            theme,
            FocusId::new(format!("{PREFIX}.overwrite.cancel")),
            "Cancel",
            ButtonVariant::Secondary,
            true,
            move |_, cx| {
                tabs.update(cx, LaunchSubTabs::protondb_cancel).ok();
            },
            focus,
            window,
            cx,
        )
    };
    let confirm = {
        let tabs = tabs.downgrade();
        button(
            theme,
            FocusId::new(format!("{PREFIX}.overwrite.confirm")),
            "Apply selected changes",
            ButtonVariant::Primary,
            editable,
            move |_, cx| {
                tabs.update(cx, LaunchSubTabs::protondb_confirm).ok();
            },
            focus,
            window,
            cx,
        )
    };
    parts.push(
        div()
            .flex()
            .gap(theme.spacing(8.0))
            .child(cancel)
            .child(confirm)
            .into_any_element(),
    );
    observed(
        div()
            .id("launch.options.protondb.overwrite")
            .role(gpui::Role::Group)
            .aria_label("ProtonDB overwrite confirmation")
            .flex()
            .flex_col()
            .gap(theme.spacing(8.0))
            .children(parts),
    )
}

/// "Smart Suggestions": the catalog and environment suggestions not
/// dismissed, with Enable / Apply / Overwrite (only while `editable`) and
/// Dismiss; `None` without any.
#[allow(clippy::too_many_lines, clippy::too_many_arguments)]
pub(super) fn smart_suggestions(
    tabs: &Entity<LaunchSubTabs>,
    card: &Entity<ProtonDbCard>,
    state: &ProtonDbGuidance,
    editable: bool,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let set = state.suggestions()?;
    let (catalog, env_vars) = (set.visible_catalog(), set.visible_env_vars());
    if catalog.is_empty() && env_vars.is_empty() {
        return None;
    }
    let pending = state.accept_pending() || !editable;
    let mut parts: Vec<AnyElement> =
        vec![text_line(theme, TextRole::Heading, SMART_TITLE).into_any_element()];
    if set.is_stale {
        parts.push(banner(
            theme,
            "launch.options.protondb.smart.stale",
            SMART_STALE,
            Tone::Warning,
        ));
    }
    if let Some(error) = state.accept_error() {
        parts.push(alert_line(
            theme,
            "launch.options.protondb.smart.error",
            &one_line(error, LINE_MAX),
        ));
    }
    let dismiss =
        |key: String, id: String, focus: &mut FocusLayer, window: &mut Window, cx: &mut App| {
            let card = card.downgrade();
            button(
                theme,
                FocusId::new(format!("{id}.dismiss")),
                "Dismiss",
                ButtonVariant::Secondary,
                true,
                move |_, cx| {
                    let key = key.clone();
                    card.update(cx, |card, cx| card.dismiss(key, cx)).ok();
                },
                focus,
                window,
                cx,
            )
        };
    let accept = |label: &'static str,
                  acceptance: Acceptance,
                  id: &str,
                  focus: &mut FocusLayer,
                  window: &mut Window,
                  cx: &mut App| {
        let tabs = tabs.downgrade();
        button(
            theme,
            FocusId::new(format!("{id}.accept")),
            label,
            ButtonVariant::Primary,
            !pending,
            move |_, cx| {
                let acceptance = acceptance.clone();
                tabs.update(cx, |tabs, cx| tabs.protondb_accept(acceptance, cx))
                    .ok();
            },
            focus,
            window,
            cx,
        )
    };
    for (row, item) in catalog.iter().enumerate() {
        let id = format!("{PREFIX}.smart.catalog.{row}");
        let mut actions: Vec<AnyElement> = Vec::new();
        if item.status == SuggestionStatus::New {
            actions.push(accept(
                "Enable",
                Acceptance::Catalog {
                    entry_id: item.entry_id.clone(),
                },
                &id,
                focus,
                window,
                cx,
            ));
        }
        actions.push(dismiss(
            item.entry_id.clone(),
            id.clone(),
            focus,
            window,
            cx,
        ));
        let mut label = div()
            .flex()
            .items_center()
            .gap(theme.spacing(8.0))
            .child(text_line(
                theme,
                TextRole::Body,
                &one_line(&item.label, LINE_MAX),
            ));
        if item.status == SuggestionStatus::AlreadyApplied {
            label = label.child(pill(
                theme,
                format!("{id}.applied"),
                "✓ Applied",
                Tone::Success,
            ));
        }
        parts.push(suggestion_row(
            theme,
            id.clone(),
            label.into_any_element(),
            &format!(
                "{} • {}",
                one_line(&item.description, LINE_MAX),
                reports(item.supporting_report_count)
            ),
            actions,
        ));
    }
    for (row, item) in env_vars.iter().enumerate() {
        let id = format!("{PREFIX}.smart.env.{row}");
        let mut actions: Vec<AnyElement> = Vec::new();
        if matches!(
            item.status,
            SuggestionStatus::New | SuggestionStatus::Conflict
        ) {
            actions.push(accept(
                if item.status == SuggestionStatus::Conflict {
                    "Overwrite"
                } else {
                    "Apply"
                },
                Acceptance::EnvVar {
                    key: item.key.clone(),
                    value: item.value.clone(),
                },
                &id,
                focus,
                window,
                cx,
            ));
        }
        actions.push(dismiss(item.key.clone(), id.clone(), focus, window, cx));
        let mut label = div()
            .flex()
            .items_center()
            .gap(theme.spacing(8.0))
            .child(code_line(
                theme,
                format!("{id}.code"),
                &format!("{}={}", item.key, item.value),
            ));
        match item.status {
            SuggestionStatus::AlreadyApplied => {
                label = label.child(pill(
                    theme,
                    format!("{id}.applied"),
                    "✓ Applied",
                    Tone::Success,
                ));
            }
            SuggestionStatus::Conflict => {
                label = label.child(pill(
                    theme,
                    format!("{id}.conflict"),
                    "⚠ Conflict",
                    Tone::Warning,
                ));
            }
            SuggestionStatus::New | SuggestionStatus::Dismissed => {}
        }
        parts.push(suggestion_row(
            theme,
            id,
            label.into_any_element(),
            &reports(item.supporting_report_count),
            actions,
        ));
    }
    Some(
        div()
            .id("launch.options.protondb.smart")
            .flex()
            .flex_col()
            .gap(theme.spacing(8.0))
            .children(parts)
            .into_any_element(),
    )
}

/// One suggestion: its label row, its note and its actions.
fn suggestion_row(
    theme: &Theme,
    id: String,
    label: AnyElement,
    note: &str,
    actions: Vec<AnyElement>,
) -> AnyElement {
    div()
        .id(id)
        .flex()
        .flex_col()
        .gap(theme.spacing(2.0))
        .child(label)
        .child(text_line(theme, TextRole::Caption, note))
        .child(div().flex().gap(theme.spacing(8.0)).children(actions))
        .into_any_element()
}
