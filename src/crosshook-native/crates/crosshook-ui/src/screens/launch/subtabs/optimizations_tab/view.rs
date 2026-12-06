//! The Optimizations sub-tab's body (see `super`): the summary pills, the
//! method warning, the preset select and "Save preset", the Recommended /
//! Advanced catalog with its groups, and the inline confirmation.
//!
//! Parity oracle: React `OptimizationsTabContent.tsx` and
//! `LaunchOptimizationsPanel.tsx`. Rows come from the catalog through the
//! view-model; no option id is named here.

use std::rc::Rc;

use crosshook_view_model::launch::options::command_args::is_method_supported;
use crosshook_view_model::launch::options::conflicts::{count_label, format_conflict_labels};
use crosshook_view_model::launch::options::optimizations::presets::overwrite_prompt;
use crosshook_view_model::launch::options::optimizations::{self as opt, tooltip_text};
use crosshook_view_model::launch::options::{
    CapabilityStatus, OptimizationCatalog, OptimizationCategory, OptimizationSection, PresetMenu,
};
use crosshook_view_model::launch::LaunchMethod;
use crosshook_widgets::focus::{FocusId, FocusLayer, Zone};
use crosshook_widgets::form::{OptionGroup, OptionPill, OptionRow, Tab, TabStrip};
use crosshook_widgets::overlay::Overlays;
use crosshook_widgets::theme::styles::{ButtonVariant, TextRole, Tone};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    Styled as _, WeakEntity, Window,
};

use super::OptimizationsTab;

mod presets;

use crate::screens::launch::subtabs::section::{
    alert_line, banner, button, conflict_choice, pill, status_line, text_line, Section,
};
use presets::presets;

/// Focus id prefix of the tab's controls.
pub const PREFIX: &str = "launch.options.opt";

/// Everything one frame needs from the tab.
struct Frame {
    catalog: Option<Rc<OptimizationCatalog>>,
    capabilities: Rc<[CapabilityStatus]>,
    catalog_error: Option<String>,
    load_error: Option<String>,
    loaded: bool,
    method: LaunchMethod,
    enabled: Vec<String>,
    menu: PresetMenu,
    section: OptimizationSection,
    conflict: bool,
    busy: bool,
    confirm: Option<(String, usize)>,
    manual_name: String,
    switching: Option<String>,
}

fn frame(tab: &OptimizationsTab) -> Frame {
    let (catalog, bundled, capabilities) = tab.lists();
    let menu = tab.draft().map_or_else(PresetMenu::default, |record| {
        PresetMenu::new(&bundled, record.preset_keys(), &record.active_preset)
    });
    let confirm = tab
        .pending_confirm()
        .map(|choice| (choice.display_name(&bundled), tab.enabled().len()));
    Frame {
        catalog,
        capabilities,
        catalog_error: tab.catalog_error().map(str::to_owned),
        load_error: tab.load_error().map(str::to_owned),
        loaded: tab.is_loaded(),
        method: tab.method(),
        enabled: tab.enabled().to_vec(),
        menu,
        section: tab.section(),
        conflict: tab.conflict(),
        busy: tab.busy(),
        confirm,
        manual_name: tab.manual_name().to_owned(),
        switching: tab.switching_notice(),
    }
}

/// The Optimizations section, with `chip` in the header's actions slot.
pub(crate) fn build(
    tab: &Entity<OptimizationsTab>,
    chip: Option<AnyElement>,
    overlays: Option<&Overlays>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let frame = frame(tab.read(cx));
    let weak = tab.downgrade();
    let mut section =
        Section::new("launch.options.opt.section", "Optimizations", opt::TITLE).actions(chip);
    let Some(catalog) = frame.catalog.clone() else {
        return match &frame.catalog_error {
            Some(error) => {
                let retry = weak.clone();
                section
                    .body(alert_line(
                        theme,
                        "launch.options.opt.catalog_error",
                        &crosshook_widgets::text::one_line(error, 240),
                        cx,
                    ))
                    .body(button(
                        theme,
                        FocusId::new(format!("{PREFIX}.catalog_retry")),
                        "Retry",
                        ButtonVariant::Secondary,
                        true,
                        move |_, cx| {
                            retry.update(cx, OptimizationsTab::retry_catalog).ok();
                        },
                        focus,
                        window,
                        cx,
                    ))
                    .build(theme)
            }
            None => section
                .body(status_line(
                    theme,
                    "launch.options.opt.loading",
                    opt::LOADING,
                    cx,
                ))
                .build(theme),
        };
    };
    section = section
        .body(text_line(theme, TextRole::Heading, opt::TITLE))
        .body(text_line(theme, TextRole::Muted, opt::INTRO))
        .body(summary(theme, &catalog, &frame, cx));
    if !is_method_supported(frame.method) {
        section = section.body(banner(
            theme,
            "launch.options.opt.method",
            opt::METHOD_WARNING,
            Tone::Warning,
        ));
    }
    if frame.conflict {
        let resolve = weak.clone();
        section = section.body(conflict_choice(
            theme,
            PREFIX,
            "This profile changed outside CrossHook while you edited its launch optimizations. Keep your changes or reload the file.",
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
            "launch.options.opt.error",
            &crosshook_widgets::text::one_line(error, 240),
            cx,
        ));
    }
    if let Some(switching) = &frame.switching {
        return section
            .body(status_line(
                theme,
                "launch.options.opt.switching",
                &crosshook_widgets::text::one_line(switching, 240),
                cx,
            ))
            .build(theme);
    }
    if !frame.loaded {
        if frame.load_error.is_none() {
            section = section.body(status_line(
                theme,
                "launch.options.opt.profile_loading",
                "Loading launch optimizations…",
                cx,
            ));
        }
        return section.build(theme);
    }
    if let Some((name, enabled)) = &frame.confirm {
        section = section.body(confirm(theme, name, *enabled, &weak, focus, window, cx));
    }
    section = section.body(presets(tab, &frame, theme, focus, window, cx));
    section = section.body(sections(
        &catalog, &frame, &weak, overlays, theme, focus, window, cx,
    ));
    section.build(theme)
}

/// "N enabled", "N common" and "N advanced".
fn summary(theme: &Theme, catalog: &OptimizationCatalog, frame: &Frame, cx: &App) -> AnyElement {
    let counts = catalog.counts(&frame.enabled);
    div()
        .flex()
        .flex_wrap()
        .gap(theme.spacing(8.0))
        .child(pill(
            theme,
            format!("{PREFIX}.summary.enabled"),
            &count_label(counts.enabled, "enabled option", "enabled options"),
            Tone::Neutral,
            cx,
        ))
        .child(pill(
            theme,
            format!("{PREFIX}.summary.common"),
            &format!("{} common", counts.common),
            Tone::Neutral,
            cx,
        ))
        .child(pill(
            theme,
            format!("{PREFIX}.summary.advanced"),
            &format!("{} advanced", counts.advanced),
            Tone::Neutral,
            cx,
        ))
        .into_any_element()
}

/// The inline "Replace current optimizations?" choice (no overlays).
fn confirm(
    theme: &Theme,
    name: &str,
    enabled: usize,
    weak: &WeakEntity<OptimizationsTab>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (title, message, apply_label) = overwrite_prompt(name, enabled);
    let mut buttons = Vec::new();
    for (suffix, label, variant, apply) in [
        ("cancel", "Cancel", ButtonVariant::Secondary, false),
        ("apply", apply_label, ButtonVariant::Primary, true),
    ] {
        let answer = weak.clone();
        buttons.push(button(
            theme,
            FocusId::new(format!("{PREFIX}.confirm.{suffix}")),
            label,
            variant,
            true,
            move |_, cx| {
                answer
                    .update(cx, |tab, cx| tab.answer_confirm(apply, cx))
                    .ok();
            },
            focus,
            window,
            cx,
        ));
    }
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(8.0))
        .debug_selector(|| format!("{PREFIX}.confirm"))
        .child(text_line(theme, TextRole::Heading, &title))
        .child(text_line(theme, TextRole::Muted, &message))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(theme.spacing(8.0))
                .children(buttons),
        )
        .into_any_element()
}

/// The Advanced tab's label: its count and how many are on.
fn advanced_label(catalog: &OptimizationCatalog, enabled: &[String]) -> String {
    let count = count_label(
        catalog.section_len(OptimizationSection::Advanced),
        "option",
        "options",
    );
    let on = catalog.counts(enabled).advanced;
    if on > 0 {
        format!("Advanced · {count} · {on} on")
    } else {
        format!("Advanced · {count}")
    }
}

#[allow(clippy::too_many_arguments)]
fn sections(
    catalog: &OptimizationCatalog,
    frame: &Frame,
    weak: &WeakEntity<OptimizationsTab>,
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
            Tab::new(
                OptimizationSection::Recommended,
                OptimizationSection::Recommended.label(),
            ),
            Tab::new(
                OptimizationSection::Advanced,
                advanced_label(catalog, &frame.enabled),
            ),
        ],
        frame.section,
    )
    .label(opt::SECTION_TABS_LABEL)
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
    catalog: &OptimizationCatalog,
    category: OptimizationCategory,
    ids: &[String],
    frame: &Frame,
    weak: &WeakEntity<OptimizationsTab>,
    overlays: Option<&Overlays>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let toggle = weak.clone();
    let locked = frame.busy;
    OptionGroup::new(format!("{PREFIX}.option"), category.label())
        .key(format!("{PREFIX}.group.{}", category.id()))
        .warning(catalog.group_warning(frame.section, category, &frame.enabled))
        .rows(
            ids.iter()
                .filter_map(|id| row(catalog, id, frame, locked))
                .collect(),
        )
        .overlays(overlays.cloned())
        .on_toggle(move |id, next, _, cx| {
            toggle.update(cx, |tab, cx| tab.toggle(id, next, cx)).ok();
        })
        .build(focus, window, cx)
}

/// How option `id` is drawn: Classic's pills and tooltip.
fn row(catalog: &OptimizationCatalog, id: &str, frame: &Frame, locked: bool) -> Option<OptionRow> {
    let entry = catalog.entry(id)?;
    let state = catalog.row(id, &frame.enabled, frame.method, &frame.capabilities)?;
    let mut pills = vec![if entry.advanced {
        OptionPill::new("Advanced", Tone::Warning)
    } else {
        OptionPill::new("Recommended", Tone::Success)
    }];
    if entry.community {
        pills.push(OptionPill::new("Community", Tone::Info));
    }
    if let Some(vendor) = state.vendor {
        pills.push(OptionPill::new(vendor, Tone::Info));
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
        disabled: state.disabled || locked,
        info: Some(tooltip_text(entry, &state).into()),
        pills,
    })
}
