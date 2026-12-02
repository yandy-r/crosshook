//! The ProtonDB card's body (see `super`): the title row with the tier badge
//! or the lookup state, the summary, the banner, Open in ProtonDB and
//! Refresh, and the community recommendation groups. The smart suggestions
//! and the overwrite confirmation are in [`extras`].
//!
//! ProtonDB text is untrusted: every string goes through the widgets'
//! one-line sanitizer before it is drawn or named.

use crosshook_view_model::launch::options::protondb::{
    banner as banner_for, meta_items, state_label, supporting_text, tier_tone, ProtonDbGuidance,
    RecommendationGroup, TierTone, COMMUNITY_EMPTY, COMMUNITY_TITLE, SUBTITLE, TITLE,
};
use crosshook_view_model::launch::options::CopyLabel;
use crosshook_widgets::focus::{FocusId, FocusLayer};
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{ButtonVariant, TextRole, Tone};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, Entity, InteractiveElement as _, IntoElement as _, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window,
};

use super::{ProtonDbCard, PREFIX};
use crate::screens::launch::subtabs::section::{
    banner, button, observed, pill, status_line, text_line,
};
use crate::screens::launch::subtabs::LaunchSubTabs;

mod extras;

/// Longest untrusted line drawn.
pub(super) const LINE_MAX: usize = 240;

/// The card for the tabs' shown profile, or `None` while it is hidden.
pub(crate) fn build(
    tabs: &Entity<LaunchSubTabs>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let card = tabs.read(cx).protondb()?.clone();
    // Nothing changes the profile while the Environment tab shows another
    // one or waits for a switch.
    let editable = tabs.read(cx).protondb_editable(cx);
    let (state, trainer_version, can_open) = {
        let card = card.read(cx);
        if card.state().app_id().is_empty() {
            return None;
        }
        (
            card.state().clone(),
            card.trainer_version().map(str::to_owned),
            card.can_open_source(),
        )
    };
    let mut body: Vec<AnyElement> = vec![header(&state, theme)];
    if let Some(snapshot) = &state.lookup().snapshot {
        let now = chrono::Utc::now();
        let items = meta_items(
            snapshot,
            state.lookup().cache.as_ref(),
            trainer_version.as_deref(),
            now,
        );
        body.push(summary(theme, &items));
    }
    if let Some(shown) = banner_for(
        true,
        state.lookup().state,
        state.lookup().snapshot.is_some(),
        state.lookup().cache.as_ref(),
    ) {
        let tone = if shown.warns() {
            Tone::Warning
        } else {
            Tone::Info
        };
        body.push(banner(
            theme,
            "launch.options.protondb.banner",
            shown.text(),
            tone,
        ));
    }
    body.push(source_row(
        &card, &state, can_open, theme, focus, window, cx,
    ));
    if let Some(snapshot) = &state.lookup().snapshot {
        body.push(text_line(theme, TextRole::Heading, COMMUNITY_TITLE).into_any_element());
        if snapshot.groups.is_empty() {
            body.push(text_line(theme, TextRole::Muted, COMMUNITY_EMPTY).into_any_element());
        }
        for (index, group) in snapshot.groups.iter().enumerate() {
            body.push(recommendation_group(
                tabs, &card, &state, editable, group, index, theme, focus, window, cx,
            ));
        }
    }
    if let Some(status) = state.status() {
        body.push(status_line(
            theme,
            "launch.options.protondb.status",
            &one_line(status, LINE_MAX),
        ));
    }
    if state.pending_overwrite().is_some() {
        body.push(extras::overwrite_confirmation(
            tabs, &state, editable, theme, focus, window, cx,
        ));
    }
    if state.lookup().snapshot.is_some() {
        if let Some(smart) =
            extras::smart_suggestions(tabs, &card, &state, editable, theme, focus, window, cx)
        {
            body.push(smart);
        }
    }
    Some(observed(
        div()
            .id("launch.options.protondb")
            .role(gpui::Role::Region)
            .aria_label(TITLE)
            .debug_selector(|| "section:ProtonDB Guidance".into())
            .flex()
            .flex_col()
            .gap(theme.spacing(12.0))
            .p(theme.spacing(16.0))
            .rounded(theme.scaled(12.0))
            .border(theme.scaled(1.0))
            .border_color(theme.color(ColorToken::ProtondbAccentBorder))
            .bg(theme.color(ColorToken::ProtondbAccentBg08))
            .children(body),
    ))
}

/// The title, the subtitle and the tier badge (or the lookup state).
fn header(state: &ProtonDbGuidance, theme: &Theme) -> AnyElement {
    let badge = match &state.lookup().snapshot {
        Some(snapshot) => {
            let label = one_line(
                &crosshook_view_model::launch::options::protondb::format_tier_label(&snapshot.tier),
                40,
            );
            pill(
                theme,
                format!("{PREFIX}.tier"),
                &label,
                tier_tone_of(tier_tone(&snapshot.tier)),
            )
        }
        None => pill(
            theme,
            format!("{PREFIX}.state"),
            state_label(state.lookup().state),
            Tone::Neutral,
        ),
    };
    div()
        .flex()
        .items_start()
        .justify_between()
        .gap(theme.spacing(12.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(theme.spacing(4.0))
                .child(observed(
                    div()
                        .id("launch.options.protondb.title")
                        .role(gpui::Role::Heading)
                        .aria_label(TITLE)
                        .child(text_line(theme, TextRole::Heading, TITLE)),
                ))
                .child(text_line(theme, TextRole::Muted, SUBTITLE)),
        )
        .child(badge)
        .into_any_element()
}

/// The badge colour family of a tier.
fn tier_tone_of(tone: TierTone) -> Tone {
    match tone {
        TierTone::Platinum => Tone::Info,
        TierTone::Gold | TierTone::Bronze => Tone::Warning,
        TierTone::Native => Tone::Success,
        TierTone::Borked => Tone::Danger,
        TierTone::Silver | TierTone::Unknown => Tone::Neutral,
    }
}

/// The summary list (`<dl>`): one "Label: value" line per item.
fn summary(
    theme: &Theme,
    items: &[crosshook_view_model::launch::options::protondb::MetaItem],
) -> AnyElement {
    div()
        .flex()
        .flex_wrap()
        .gap(theme.spacing(12.0))
        .children(items.iter().map(|item| {
            text_line(
                theme,
                TextRole::Body,
                &format!("{}: {}", item.label, one_line(&item.value, 60)),
            )
            .into_any_element()
        }))
        .into_any_element()
}

/// "Open in ProtonDB ↗" and "Refresh".
#[allow(clippy::too_many_arguments)]
fn source_row(
    card: &Entity<ProtonDbCard>,
    state: &ProtonDbGuidance,
    can_open: bool,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let mut row = div().flex().flex_wrap().gap(theme.spacing(8.0));
    if can_open {
        let card = card.downgrade();
        row = row.child(button(
            theme,
            FocusId::new(format!("{PREFIX}.open")),
            "Open in ProtonDB ↗",
            ButtonVariant::Secondary,
            true,
            move |_, cx| {
                card.update(cx, ProtonDbCard::open_source).ok();
            },
            focus,
            window,
            cx,
        ));
    }
    let refresh = card.downgrade();
    row.child(button(
        theme,
        FocusId::new(format!("{PREFIX}.refresh")),
        if state.is_loading() {
            "Refreshing…"
        } else {
            "Refresh"
        },
        ButtonVariant::Secondary,
        !state.is_loading(),
        move |_, cx| {
            refresh.update(cx, ProtonDbCard::refresh).ok();
        },
        focus,
        window,
        cx,
    ))
    .into_any_element()
}

/// A `<code>` line of untrusted text, its debug selector `code:<text>`.
pub(super) fn code_line(theme: &Theme, id: String, text: &str) -> AnyElement {
    let text = one_line(text, LINE_MAX);
    let selector = format!("code:{text}");
    observed(
        crosshook_widgets::theme::styles::text(theme, TextRole::Mono)
            .apply(div())
            .id(id)
            .role(gpui::Role::Code)
            .aria_label(text.clone())
            .debug_selector(move || selector.clone())
            .child(text),
    )
}

/// The label of item `key`'s Copy button.
pub(super) fn copy_text(state: &ProtonDbGuidance, key: &str, idle: &'static str) -> &'static str {
    match state.copy_label(key) {
        Some(CopyLabel::Copy) | None => idle,
        Some(label) => label.text(),
    }
}

/// One community recommendation group: title, summary, its variables with
/// Copy and "Apply Suggested Env Vars", its launch options with Copy, and
/// its notes.
#[allow(clippy::too_many_arguments)]
fn recommendation_group(
    tabs: &Entity<LaunchSubTabs>,
    card: &Entity<ProtonDbCard>,
    state: &ProtonDbGuidance,
    editable: bool,
    group: &RecommendationGroup,
    index: usize,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let key = group.key(index);
    let id = format!("{PREFIX}.group.{index}");
    let mut parts: Vec<AnyElement> =
        vec![
            text_line(theme, TextRole::Body, &one_line(&group.title, LINE_MAX)).into_any_element(),
        ];
    if !group.summary.is_empty() {
        parts.push(
            text_line(theme, TextRole::Muted, &one_line(&group.summary, LINE_MAX))
                .into_any_element(),
        );
    }
    for (row, env) in group.env_vars.iter().enumerate() {
        let text = format!("{}={}", env.key, env.value);
        let copy_key = format!("{key}:{}", env.key);
        parts.push(copy_item(
            card,
            state,
            &text,
            &supporting_text(&env.source_label, env.supporting_report_count),
            copy_key,
            format!("{id}.env.{row}"),
            "Copy",
            theme,
            focus,
            window,
            cx,
        ));
    }
    if !group.env_vars.is_empty() {
        let applying = state.applying_group() == Some(key.as_str());
        let (tabs, group, key) = (tabs.downgrade(), group.clone(), key.clone());
        parts.push(button(
            theme,
            FocusId::new(format!("{id}.apply")),
            if applying {
                "Applying…"
            } else {
                "Apply Suggested Env Vars"
            },
            ButtonVariant::Primary,
            // One apply at a time, and none while a confirmation is open.
            editable && state.applying_group().is_none() && state.pending_overwrite().is_none(),
            move |_, cx| {
                let (group, key) = (group.clone(), key.clone());
                tabs.update(cx, |tabs, cx| tabs.protondb_apply(group, key, cx))
                    .ok();
            },
            focus,
            window,
            cx,
        ));
    }
    for (row, option) in group.launch_options.iter().enumerate() {
        let text = option.text.trim();
        if text.is_empty() {
            continue;
        }
        parts.push(copy_item(
            card,
            state,
            text,
            &supporting_text(&option.source_label, option.supporting_report_count),
            format!("{key}:launch:{row}"),
            format!("{id}.launch.{row}"),
            "Copy Launch Options",
            theme,
            focus,
            window,
            cx,
        ));
    }
    for note in &group.notes {
        parts.push(
            text_line(theme, TextRole::Muted, &one_line(&note.text, LINE_MAX)).into_any_element(),
        );
        if !note.source_label.is_empty() {
            parts.push(
                text_line(
                    theme,
                    TextRole::Caption,
                    &one_line(&note.source_label, LINE_MAX),
                )
                .into_any_element(),
            );
        }
    }
    div()
        .id(id)
        .flex()
        .flex_col()
        .gap(theme.spacing(6.0))
        .children(parts)
        .into_any_element()
}

/// A copyable line: the code text, its note, and Copy.
#[allow(clippy::too_many_arguments)]
fn copy_item(
    card: &Entity<ProtonDbCard>,
    state: &ProtonDbGuidance,
    text: &str,
    note: &str,
    copy_key: String,
    id: String,
    idle: &'static str,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let label = copy_text(state, &copy_key, idle);
    let copy = {
        let (card, text, copy_key) = (card.downgrade(), text.to_owned(), copy_key.clone());
        button(
            theme,
            FocusId::new(format!("{id}.copy")),
            label,
            ButtonVariant::Secondary,
            true,
            move |_, cx| {
                let (text, copy_key) = (text.clone(), copy_key.clone());
                card.update(cx, |card, cx| card.copy(copy_key, text, cx))
                    .ok();
            },
            focus,
            window,
            cx,
        )
    };
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(2.0))
        .child(code_line(theme, format!("{id}.code"), text))
        .when(!note.is_empty(), |item| {
            item.child(text_line(
                theme,
                TextRole::Caption,
                &one_line(note, LINE_MAX),
            ))
        })
        .child(div().flex().child(copy))
        .into_any_element()
}
