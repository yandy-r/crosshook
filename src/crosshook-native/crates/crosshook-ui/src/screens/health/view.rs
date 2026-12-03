//! Drawing the Health dashboard: alerts, summary cards, the table toolbar, the issue
//! table and the selected profile's details.

use crosshook_view_model::health::dashboard::{SCAN_FAILED, UNKNOWN_PROFILE_ALERT};
use crosshook_view_model::health::{HealthIntent, StatusFilter};
use crosshook_widgets::focus::{A11y, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::form::{Field, TextInput};
use crosshook_widgets::r#virtual::VirtualTable;
use crosshook_widgets::skeleton::Skeleton;
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, TextRole, Tone};
use crosshook_widgets::theme::{ColorToken, LengthToken, Theme};
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, Div, Entity, InteractiveElement as _,
    IntoElement as _, ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window,
};

use super::{field_of, HealthScreen, RECHECK_ALL_ID, TABLE_HEIGHT, TABLE_ID};
use crate::format::format_relative_time;

/// Draws the page and registers its controls in the content zone.
pub fn build(
    screen: &Entity<HealthScreen>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let view = screen.read(cx);
    let vm = &view.vm;
    let loading = vm.loading();
    let summary = vm.summary().cloned();
    let has_cached = !vm.cached().is_empty();
    let failed = vm.error().is_some();
    let unknown = vm.has_unknown_profile();
    let degraded = vm.degraded();
    let announcement = vm.announcement().map(str::to_owned);
    let cards = cards(&theme, view, cx);
    let pills = status_pills(&theme, view);

    let retry = failed.then(|| {
        button(&theme, screen, "health.retry", "Retry", false, |s, cx| {
            s.send(HealthIntent::RecheckAll, cx);
        })
        .build(focus, window, cx)
    });
    let recheck_label = if loading {
        "↻ Checking..."
    } else {
        "↻ Re-check All"
    };
    let recheck_all = button(
        &theme,
        screen,
        RECHECK_ALL_ID,
        recheck_label,
        loading,
        |s, cx| s.send(HealthIntent::RecheckAll, cx),
    )
    .build(focus, window, cx);

    let mut page = div().flex().flex_col().gap(theme.spacing(12.0));
    if let Some(retry) = retry {
        page = page.child(alert(&theme, "health.error", SCAN_FAILED).child(retry));
    }
    if unknown {
        page = page.child(alert(&theme, "health.unknown", UNKNOWN_PROFILE_ALERT));
    }
    if degraded {
        page = page.child(banner(
            &theme,
            "health.degraded",
            Tone::Warning,
            "Metadata is unavailable: showing a live scan without cached results or launch history.",
        ));
    }
    page = page
        .child(heading(
            &theme,
            "Health overview",
            "Monitor profile readiness across launch, version, and offline checks",
            "Review the current health snapshot, track recheck progress, and spot stale or broken \
             profiles before they interrupt a launch.",
        ))
        .child(cards)
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(theme.spacing(8.0))
                .child(pills)
                .child(div().flex_1())
                .child(recheck_all),
        );
    if let Some(summary) = &summary {
        if !loading && summary.total == 0 {
            page = page.child(muted(&theme, "No profiles configured yet."));
        }
    }

    if summary.is_some() {
        page = page.child(live_section(screen, &theme, focus, window, cx));
    } else if has_cached {
        page = page.child(cached_section(screen, &theme, focus, window, cx));
    }
    if let Some(text) = announcement {
        page = page.child(
            div()
                .id("health.announcement")
                .debug_selector(|| "health.announcement".to_owned())
                .role(gpui::Role::Status)
                .child(text),
        );
    }
    page.into_any_element()
}

fn button(
    theme: &Theme,
    screen: &Entity<HealthScreen>,
    id: &'static str,
    label: &'static str,
    disabled: bool,
    on: impl Fn(&mut HealthScreen, &mut gpui::Context<HealthScreen>) + 'static,
) -> Focusable {
    action(
        theme,
        screen,
        id,
        label.into(),
        A11y::new(Role::Button, label),
        disabled,
        on,
    )
}

pub(super) fn action(
    theme: &Theme,
    screen: &Entity<HealthScreen>,
    id: impl Into<crosshook_widgets::focus::FocusId>,
    label: gpui::SharedString,
    a11y: A11y,
    disabled: bool,
    on: impl Fn(&mut HealthScreen, &mut gpui::Context<HealthScreen>) + 'static,
) -> Focusable {
    let face = styles::button(theme, ButtonVariant::Secondary, ButtonSize::Compact)
        .apply(div().flex().items_center().justify_center())
        .min_h(theme.length(LengthToken::TouchTargetMin))
        .when(disabled, |el| el.opacity(0.5))
        .child(label);
    let screen = screen.downgrade();
    Focusable::new(id, Zone::Content, a11y, face)
        .disabled(disabled)
        .on_activate(move |_, cx| {
            _ = screen.update(cx, |screen, cx| on(screen, cx));
        })
}

fn alert(theme: &Theme, id: &'static str, text: &'static str) -> gpui::Stateful<Div> {
    styles::tone(theme, Tone::Danger)
        .apply(div().id(id).role(gpui::Role::Alert))
        .debug_selector(move || id.to_owned())
        .flex()
        .items_center()
        .gap(theme.spacing(8.0))
        .px(theme.spacing(10.0))
        .py(theme.spacing(6.0))
        .child(text)
}

fn banner(theme: &Theme, id: &'static str, tone: Tone, text: &'static str) -> AnyElement {
    styles::tone(theme, tone)
        .apply(div().id(id).role(gpui::Role::Status))
        .debug_selector(move || id.to_owned())
        .px(theme.spacing(10.0))
        .py(theme.spacing(6.0))
        .child(text)
        .into_any_element()
}

pub(super) fn muted(theme: &Theme, text: impl Into<gpui::SharedString>) -> Div {
    styles::text(theme, TextRole::Muted)
        .apply(div())
        .child(text.into())
}

fn heading(theme: &Theme, eyebrow: &str, title: &'static str, description: &'static str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(4.0))
        .child(
            styles::text(theme, TextRole::Eyebrow)
                .apply(div())
                .child(eyebrow.to_uppercase()),
        )
        .child(
            styles::text(theme, TextRole::Heading)
                .apply(div())
                .child(title),
        )
        .child(muted(theme, description))
}

fn cards(theme: &Theme, view: &HealthScreen, cx: &App) -> AnyElement {
    let vm = &view.vm;
    let row = div()
        .id("health.cards")
        .debug_selector(|| "health.cards".to_owned())
        .flex()
        .flex_wrap()
        .gap(theme.spacing(12.0));
    if vm.loading() && vm.summary().is_none() {
        // Static under reduced motion (the skeleton checks it).
        return row
            .children((0..4).map(|i| {
                Skeleton::card(gpui::ElementId::NamedInteger(
                    "health.card.skeleton".into(),
                    i,
                ))
                .size(theme.scaled(160.), theme.scaled(72.))
                .lines(2)
                .build(theme, cx)
            }))
            .into_any_element();
    }
    let summary = vm.summary();
    let value = |pick: fn(&crosshook_view_model::health::Summary) -> usize| {
        summary.map_or_else(|| "—".to_owned(), |s| pick(s).to_string())
    };
    let cards = [
        ("Total", value(|s| s.total), ColorToken::Accent),
        ("Healthy", value(|s| s.healthy), ColorToken::Success),
        ("Stale", value(|s| s.stale), ColorToken::Warning),
        ("Broken", value(|s| s.broken), ColorToken::Danger),
    ];
    row.children(cards.into_iter().map(|(label, value, accent)| {
        let id = format!("health.card.{}", label.to_lowercase());
        div()
            .id(gpui::SharedString::from(id.clone()))
            .debug_selector(move || id.clone())
            .role(gpui::Role::Group)
            .aria_label(format!("{label}: {value}"))
            .min_w(theme.scaled(140.))
            .flex()
            .flex_col()
            .px(theme.spacing(12.0))
            .py(theme.spacing(8.0))
            .rounded(theme.spacing(8.0))
            .border_1()
            .border_color(theme.color(ColorToken::BorderMuted))
            .bg(theme.color(ColorToken::Surface))
            .child(
                styles::text(theme, TextRole::Title)
                    .apply(div())
                    .text_color(theme.color(accent))
                    .child(value),
            )
            .child(muted(theme, label))
    }))
    .into_any_element()
}

fn status_pills(theme: &Theme, view: &HealthScreen) -> AnyElement {
    let vm = &view.vm;
    let mut pills: Vec<String> = Vec::new();
    if vm.loading() {
        pills.push("Checking profile health…".to_owned());
    }
    match vm.summary() {
        Some(summary) => {
            if !summary.validated_at.is_empty() {
                pills.push(format!(
                    "Last checked {}",
                    format_relative_time(
                        &summary.validated_at,
                        chrono::Local::now().fixed_offset()
                    )
                ));
            }
            if summary.broken == 0 && summary.stale == 0 && summary.total > 0 {
                pills.push("All profiles are currently healthy".to_owned());
            }
        }
        None if !vm.cached().is_empty() => {
            pills.push("Showing cached results while refreshing".to_owned());
        }
        None => {}
    }
    div()
        .id("health.pills")
        .role(gpui::Role::Status)
        .flex()
        .flex_wrap()
        .gap(theme.spacing(6.0))
        .children(pills.into_iter().map(|text| {
            styles::tone(theme, Tone::Neutral)
                .apply(div())
                .px(theme.spacing(8.0))
                .rounded_full()
                .child(text)
        }))
        .into_any_element()
}

fn live_section(
    screen: &Entity<HealthScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let view = screen.read(cx);
    let filter = view.vm.filter();
    let shown = view.vm.visible().len();
    let total = view.vm.rows().len();
    let state = view.live.clone();
    let search_text = view.search_text.clone();
    let search_state = view.search.clone();
    let selected = view.selected.clone();

    let pills: Vec<AnyElement> = StatusFilter::PILLS
        .into_iter()
        .map(|(value, label)| {
            let pressed = value == filter;
            let id = format!("health.filter.{}", label.to_lowercase());
            let theme = theme.clone();
            let face_tone = if pressed { Tone::Accent } else { Tone::Neutral };
            let screen_weak = screen.downgrade();
            Focusable::new(
                id,
                Zone::Content,
                A11y::new(Role::Radio, label).checked(pressed),
                styles::tone(&theme, face_tone)
                    .apply(div().flex().items_center())
                    .px(theme.spacing(10.0))
                    .min_h(theme.length(LengthToken::TouchTargetMin))
                    .rounded_full()
                    .child(label),
            )
            .on_activate(move |_, cx| {
                _ = screen_weak.update(cx, |s, cx| s.send(HealthIntent::Filter(value), cx));
            })
            .build(focus, window, cx)
        })
        .collect();
    let search = TextInput::new("health.search", &search_state, search_text)
        .label("Filter profiles by name")
        .placeholder("Filter profiles...")
        .on_change({
            let screen = screen.downgrade();
            move |text, _, cx| {
                let text: String = text.chars().take(200).collect();
                _ = screen.update(cx, |screen, cx| screen.search_changed(text, cx));
            }
        })
        .build(focus, window, cx);

    let table = VirtualTable::new(TABLE_ID, "Profile health status", &state)
        .on_sort({
            let screen = screen.downgrade();
            move |column, _, cx| {
                if let Some(field) = field_of(column) {
                    _ = screen.update(cx, |s, cx| s.send(HealthIntent::SortBy(field), cx));
                }
            }
        })
        .on_activate({
            let screen = screen.downgrade();
            move |row, _, cx| {
                _ = screen.update(cx, |s, cx| s.activate_row(row, cx));
            }
        })
        .build(focus, window, cx);

    let details = selected
        .and_then(|name| screen.read(cx).vm.report(&name).cloned())
        .map(|report| super::details::build(screen, theme, &report, focus, window, cx));

    div()
        .id("health.status")
        .flex()
        .flex_col()
        .gap(theme.spacing(10.0))
        .child(heading(
            theme,
            "Primary status",
            "Profile status",
            "Filter, recheck, scan version status, and expand rows for detailed remediation \
             guidance.",
        ))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_end()
                .gap(theme.spacing(8.0))
                .child(
                    div()
                        .id("health.filter")
                        .role(gpui::Role::RadioGroup)
                        .aria_label("Filter by status")
                        .flex()
                        .gap(theme.spacing(6.0))
                        .children(pills),
                )
                .child(
                    div().min_w(theme.scaled(220.)).flex_1().child(
                        Field::new("health.search", "Filter profiles by name").child(search),
                    ),
                )
                .child(muted(theme, format!("Showing {shown} of {total}"))),
        )
        .child(wide(theme, "health.table.scroll", TABLE_HEIGHT, table))
        .when(shown == 0 && total > 0, |el| {
            el.child(muted(theme, "No profiles match the current filter."))
        })
        .children(details)
        .into_any_element()
}

fn cached_section(
    screen: &Entity<HealthScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let state = screen.read(cx).cached.clone();
    let rows = state.list().count();
    let table = VirtualTable::new("health.cached", "Profile health status (cached)", &state)
        .build(focus, window, cx);
    div()
        .id("health.cached-status")
        .debug_selector(|| "health.cached-status".to_owned())
        .flex()
        .flex_col()
        .gap(theme.spacing(10.0))
        .child(heading(
            theme,
            "Primary status",
            "Cached profile status",
            "The last cached snapshot is shown while CrossHook refreshes the latest health \
             results.",
        ))
        .child(muted(theme, "Cached — checking..."))
        .child(
            div()
                .h(theme.scaled(36. * (rows.min(10) as f32 + 1.)))
                .child(table),
        )
        .into_any_element()
}

/// A table box `height` tall that scrolls sideways below [`super::table::MIN_TABLE_WIDTH`],
/// so the Name column stays readable at the narrowest window.
fn wide(theme: &Theme, id: &'static str, height: f32, table: AnyElement) -> AnyElement {
    div()
        .id(id)
        .w_full()
        .overflow_x_scroll()
        .child(
            div()
                .min_w(theme.scaled(super::table::MIN_TABLE_WIDTH))
                .h(theme.scaled(height))
                .child(table),
        )
        .into_any_element()
}
