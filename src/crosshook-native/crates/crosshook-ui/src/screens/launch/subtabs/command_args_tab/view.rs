//! The Command Arguments sub-tab's body (see `super`): the summary chips, the
//! method warning, the Recommended / Advanced catalog with its groups and
//! rows, and the ordered custom tokens.
//!
//! Parity oracle: React `CommandArgumentsTabContent.tsx` and
//! `CommandArgumentsPanel.tsx`. Classic's "i" button and tooltip are the
//! icon set's info button with the shared tooltip (or, without overlays, the
//! same text as the button's accessible description).

use std::rc::Rc;

use crosshook_view_model::launch::options::command_args::{
    self as args, count_label, custom, format_conflict_labels, is_method_supported, tooltip_text,
};
use crosshook_view_model::launch::options::{ArgCategory, ArgSection, CommandArgCatalog};
use crosshook_widgets::focus::{FocusLayer, Zone};
use crosshook_widgets::form::{OptionGroup, OptionPill, OptionRow, Tab, TabStrip};
use crosshook_widgets::overlay::Overlays;
use crosshook_widgets::theme::styles::{TextRole, Tone};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, Entity, IntoElement, ParentElement as _, Styled as _, WeakEntity, Window,
};

use super::CommandArgsTab;
use crate::screens::launch::subtabs::section::{
    alert_line, banner, button, conflict_choice, labelled_button, pill, status_line, text_line,
    Section,
};

mod tokens;

use tokens::custom_tokens;

/// Focus id prefix of the tab's controls.
pub const PREFIX: &str = "launch.options.args";

/// Everything one frame needs from the tab.
struct Frame {
    catalog: Option<Rc<CommandArgCatalog>>,
    catalog_error: Option<String>,
    load_error: Option<String>,
    loaded: bool,
    method_supported: bool,
    method: crosshook_view_model::launch::LaunchMethod,
    enabled: Vec<String>,
    tokens: Vec<custom::CustomTokenRow>,
    filled: usize,
    section: ArgSection,
    conflict: bool,
    /// The deferred-switch notice, while one waits.
    switching: Option<String>,
}

/// The Command Arguments section, with `chip` in the header's actions slot.
pub(crate) fn build(
    tab: &Entity<CommandArgsTab>,
    chip: Option<AnyElement>,
    overlays: Option<&Overlays>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let frame = {
        let state = tab.read(cx);
        Frame {
            catalog: state.shared_catalog(),
            catalog_error: state.catalog_error().map(str::to_owned),
            load_error: state.load_error().map(str::to_owned),
            loaded: state.is_loaded(),
            method_supported: is_method_supported(state.method()),
            method: state.method(),
            enabled: state.enabled().to_vec(),
            tokens: state.tokens().rows().to_vec(),
            filled: state.tokens().filled(),
            section: state.section(),
            conflict: state.conflict(),
            switching: state
                .switching()
                .map(|(from, to)| format!("Saving {from}'s arguments before showing {to}…")),
        }
    };
    let weak = tab.downgrade();
    let mut section = Section::new(
        "launch.options.args.section",
        "Command Arguments",
        "Launch Command Arguments",
    )
    .actions(chip);
    let Some(catalog) = frame.catalog.as_ref() else {
        let text = frame.catalog_error.as_deref().unwrap_or(args::LOADING);
        return section
            .body(status_line(theme, "launch.options.args.loading", text, cx))
            .build(theme);
    };
    section = section
        .body(text_line(theme, TextRole::Heading, args::TITLE))
        .body(text_line(theme, TextRole::Muted, args::INTRO))
        .body(summary(theme, catalog, &frame, cx));
    if !frame.method_supported {
        section = section.body(banner(
            theme,
            "launch.options.args.method",
            args::METHOD_WARNING,
            Tone::Warning,
        ));
    }
    if frame.conflict {
        let resolve = weak.clone();
        section = section.body(conflict_choice(
            theme,
            PREFIX,
            "This profile changed outside CrossHook while you edited its command arguments. Keep your changes or reload the file.",
            move |keep_mine, cx| {
                resolve
                    .update(cx, |tab, cx| tab.resolve_conflict(keep_mine, cx))
                    .ok();
            },
            focus,
            window,
            cx,
        ));
    }
    if let Some(error) = &frame.load_error {
        section = section.body(alert_line(
            theme,
            "launch.options.args.error",
            &crosshook_widgets::text::one_line(error, 240),
            cx,
        ));
    }
    if let Some(switching) = &frame.switching {
        // The outgoing profile's arguments are not editable under the
        // incoming profile's name (see the Environment tab).
        return section
            .body(status_line(
                theme,
                "launch.options.args.switching",
                &crosshook_widgets::text::one_line(switching, 240),
                cx,
            ))
            .build(theme);
    }
    // Rows are drawn once the profile's arguments are loaded: before that a
    // toggle would show (and lose) a state that is not the profile's.
    if !frame.loaded {
        if frame.load_error.is_none() {
            section = section.body(status_line(
                theme,
                "launch.options.args.profile_loading",
                "Loading command arguments…",
                cx,
            ));
        }
        return section.build(theme);
    }
    section = section.body(sections(
        catalog, &frame, &weak, overlays, theme, focus, window, cx,
    ));
    section = section.body(custom_tokens(&frame, tab, theme, focus, window, cx));
    section.build(theme)
}

/// "N enabled arguments" and "N custom tokens".
fn summary(theme: &Theme, catalog: &CommandArgCatalog, frame: &Frame, cx: &App) -> AnyElement {
    let enabled = catalog.selected(&frame.enabled).len();
    div()
        .flex()
        .flex_wrap()
        .gap(theme.spacing(8.0))
        .child(pill(
            theme,
            format!("{PREFIX}.summary.enabled"),
            &count_label(enabled, "enabled argument", "enabled arguments"),
            Tone::Neutral,
            cx,
        ))
        .child(pill(
            theme,
            format!("{PREFIX}.summary.custom"),
            &count_label(frame.filled, "custom token", "custom tokens"),
            Tone::Neutral,
            cx,
        ))
        .into_any_element()
}

/// The Advanced tab's label: its count and how many are on.
fn advanced_label(catalog: &CommandArgCatalog, enabled: &[String]) -> String {
    let count = count_label(
        catalog.section_len(ArgSection::Advanced),
        "argument",
        "arguments",
    );
    let on = catalog
        .selected(enabled)
        .iter()
        .filter(|id| catalog.entry(id).is_some_and(|entry| entry.advanced))
        .count();
    if on > 0 {
        format!("Advanced · {count} · {on} on")
    } else {
        format!("Advanced · {count}")
    }
}

#[allow(clippy::too_many_arguments)]
fn sections(
    catalog: &CommandArgCatalog,
    frame: &Frame,
    weak: &WeakEntity<CommandArgsTab>,
    overlays: Option<&Overlays>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let select = weak.clone();
    let strip = TabStrip::new(
        format!("{PREFIX}.level"),
        vec![
            Tab::new(ArgSection::Recommended, ArgSection::Recommended.label()),
            Tab::new(
                ArgSection::Advanced,
                advanced_label(catalog, &frame.enabled),
            ),
        ],
        frame.section,
    )
    .label(args::SECTION_TABS_LABEL)
    .zone(Zone::Content)
    .on_select(move |&section, _, cx| {
        select
            .update(cx, |tab, cx| tab.select_section(section, cx))
            .ok();
    })
    .build(focus, window, cx);
    let mut body = div()
        .flex()
        .flex_col()
        .gap(theme.spacing(12.0))
        .child(strip)
        .child(text_line(theme, TextRole::Muted, frame.section.copy()));
    for (category, entries) in catalog.groups(frame.section) {
        let ids: Vec<String> = entries.iter().map(|entry| entry.id.clone()).collect();
        body = body.child(group(
            catalog, category, &ids, frame, weak, overlays, focus, window, cx,
        ));
    }
    body.into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn group(
    catalog: &CommandArgCatalog,
    category: ArgCategory,
    ids: &[String],
    frame: &Frame,
    weak: &WeakEntity<CommandArgsTab>,
    overlays: Option<&Overlays>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let toggle = weak.clone();
    OptionGroup::new(format!("{PREFIX}.arg"), category.label())
        .key(format!("{PREFIX}.group.{}", category.id()))
        .warning(catalog.group_warning(frame.section, category, &frame.enabled))
        .rows(
            ids.iter()
                .filter_map(|id| row(catalog, id, frame))
                .collect(),
        )
        .overlays(overlays.cloned())
        .on_toggle(move |id, next, _, cx| {
            toggle.update(cx, |tab, cx| tab.toggle(id, next, cx)).ok();
        })
        .build(focus, window, cx)
}

/// How argument `id` is drawn: Classic's pills and tooltip.
fn row(catalog: &CommandArgCatalog, id: &str, frame: &Frame) -> Option<OptionRow> {
    let entry = catalog.entry(id)?;
    let state = catalog.row(id, &frame.enabled, frame.method)?;
    let mut pills = vec![if entry.advanced {
        OptionPill::new("Advanced", Tone::Warning)
    } else {
        OptionPill::new("Recommended", Tone::Success)
    }];
    if entry.community {
        pills.push(OptionPill::new("Community", Tone::Info));
    }
    if !entry.tokens.is_empty() {
        pills.push(OptionPill::new(entry.tokens.join(" "), Tone::Neutral));
    }
    if !state.conflict_labels.is_empty() {
        pills.push(OptionPill::new(
            format!("Conflicts with {}", state.conflict_labels.join(", ")),
            Tone::Warning,
        ));
    }
    if !state.blocked_by.is_empty() {
        pills.push(OptionPill::new(
            format!("Blocked by {}", format_conflict_labels(&state.blocked_by)),
            Tone::Warning,
        ));
    }
    if let Some(reason) = state.disabled_reason {
        pills.push(OptionPill::new(reason, Tone::Neutral));
    }
    Some(OptionRow {
        id: entry.id.clone().into(),
        label: entry.label.clone().into(),
        description: entry.description.clone().into(),
        checked: state.enabled,
        disabled: state.disabled,
        info: Some(tooltip_text(entry, &state).into()),
        pills,
    })
}
