//! The status toolbar and filter bar (Classic `HostToolStatusToolbar` and
//! `HostToolFilterBar`).

use crosshook_view_model::host_tools::select::{detected_host, showing_line};
use crosshook_view_model::host_tools::{AvailabilityFilter, CategoryFilter, Intent};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::form::{Field, Select, SelectOption, TextInput};
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{self, ButtonVariant, SurfaceKind, TextRole, Tone};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, Entity, IntoElement as _,
    ParentElement as _, Styled as _, Window,
};

use super::{HostToolsScreen, REFRESH_ID};
use crate::screens::discover::controls::{button, pill};

/// Focus id of the search input.
pub const SEARCH_ID: &str = "host-tools.search";
/// Focus id of the Category select.
pub const CATEGORY_ID: &str = "host-tools.category";
/// Focus id of the Availability select.
pub const AVAILABILITY_ID: &str = "host-tools.availability";
/// Focus id of Clear filters.
pub const CLEAR_ID: &str = "host-tools.clear";
/// Classic's Stale chip tooltip, shown beside the chip (no hover on a pad).
const STALE_HINT: &str = "The cached snapshot is older than 24 hours.";
/// Longest distro family shown.
const MAX_FAMILY: usize = 40;

fn status(theme: &Theme, label: &'static str, value: String) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(theme.spacing(6.0))
        .child(
            styles::text(theme, TextRole::Muted)
                .apply(div())
                .child(label),
        )
        .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(value))
}

/// The toolbar: status line, Refresh checks, then the filters.
pub(super) fn build(
    screen: &Entity<HostToolsScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (last_checked, stale, family, showing, refreshing, label) = {
        let model = &screen.read(cx).model;
        let family = model
            .snapshot()
            .map_or("", |snapshot| snapshot.detected_distro_family.as_str());
        (
            model.last_checked().to_owned(),
            model.snapshot().is_some_and(|snapshot| snapshot.stale),
            one_line(detected_host(family), MAX_FAMILY),
            showing_line(model.filtered().len(), model.tools().len()),
            model.is_refreshing(),
            model.refresh_label(),
        )
    };
    let stale_chip = stale.then(|| {
        div()
            .flex()
            .items_center()
            .gap(theme.spacing(6.0))
            .child(pill(theme, Tone::Warning, "Stale"))
            .child(
                styles::text(theme, TextRole::Subtle)
                    .apply(div())
                    .child(STALE_HINT),
            )
    });
    let statuses = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(theme.spacing(16.0))
        .child(
            status(theme, "Last checked", last_checked)
                .when_some(stale_chip, gpui::ParentElement::child),
        )
        .child(status(theme, "Detected host", family))
        .child(status(theme, "Showing", showing));
    let target = screen.clone();
    let refresh = button(
        theme,
        REFRESH_ID,
        label,
        ButtonVariant::Secondary,
        refreshing,
    )
    .on_activate(move |_, cx| target.update(cx, |s, cx| s.send(Intent::Refresh, cx)))
    .build(focus, window, cx);
    styles::surface(theme, SurfaceKind::Inset)
        .apply(div())
        .flex()
        .flex_col()
        .gap(theme.spacing(12.0))
        .p(theme.spacing(12.0))
        .child(statuses)
        .child(div().flex().child(refresh))
        .child(filters(screen, theme, focus, window, cx))
        .into_any_element()
}

fn filters(
    screen: &Entity<HostToolsScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (selected, disabled, query, active, states, input) = {
        let page = screen.read(cx);
        let model = &page.model;
        (
            (model.filters().category, model.filters().availability),
            model.filters_disabled(),
            model.filters().query.clone(),
            model.filters().is_active(),
            page.selects.clone(),
            page.search_input.clone(),
        )
    };
    let target = screen.clone();
    let category = Select::new(
        CATEGORY_ID,
        &states[0],
        CategoryFilter::ALL
            .iter()
            .map(|filter| SelectOption::new(*filter, filter.label()))
            .collect(),
        Some(&selected.0),
    )
    .label("Category")
    .disabled(disabled)
    .on_change(move |value: &CategoryFilter, _, cx| {
        target.update(cx, |s, cx| s.send(Intent::SetCategory(*value), cx));
    })
    .build(focus, window, cx);
    let target = screen.clone();
    let availability = Select::new(
        AVAILABILITY_ID,
        &states[1],
        AvailabilityFilter::ALL
            .iter()
            .map(|filter| SelectOption::new(*filter, filter.label()))
            .collect(),
        Some(&selected.1),
    )
    .label("Availability")
    .disabled(disabled)
    .on_change(move |value: &AvailabilityFilter, _, cx| {
        target.update(cx, |s, cx| s.send(Intent::SetAvailability(*value), cx));
    })
    .build(focus, window, cx);
    let target = screen.clone();
    let search = TextInput::new(SEARCH_ID, &input, query)
        .label("Search host tools")
        .placeholder("Search host tools")
        .disabled(disabled)
        .on_change(move |text, _, cx| {
            target.update(cx, |s, cx| s.send(Intent::SetQuery(text), cx));
        })
        .build(focus, window, cx);
    let target = screen.clone();
    let clear = button(
        theme,
        CLEAR_ID,
        "Clear filters",
        ButtonVariant::Ghost,
        disabled || !active,
    )
    .on_activate(move |_, cx| target.update(cx, |s, cx| s.send(Intent::ClearFilters, cx)))
    .build(focus, window, cx);
    div()
        .flex()
        .flex_wrap()
        .items_end()
        .gap(theme.spacing(12.0))
        .child(Field::new(CATEGORY_ID, "Category").child(category))
        .child(Field::new(AVAILABILITY_ID, "Availability").child(availability))
        .child(
            div()
                .flex_1()
                .min_w(theme.scaled(220.0))
                .child(Field::new(SEARCH_ID, "Search").child(search)),
        )
        .child(clear)
        .into_any_element()
}
