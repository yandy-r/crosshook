//! The facet bar (Classic `DiscoveryFacetBar`): four single-select
//! dimensions (game title, loading mode, compatibility, source tap) plus
//! removable chips for the active selections. Counts come from the backend
//! facet pass, so they match Classic for the same catalog.

use crosshook_view_model::discovery::{
    band_label, loading_mode_label, short_tap_label, DiscoveryIntent, FacetKey, FacetValue,
    BAND_ORDER, LOADING_MODE_ORDER, TITLE_MENU_CAP,
};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::form::{Field, Select, SelectOption};
use crosshook_widgets::theme::styles::ButtonVariant;
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, Entity, IntoElement as _, ParentElement as _, Styled as _, Window,
};

use super::controls::{button, chip};
use super::DiscoverScreen;

/// The "All" sentinel of every facet select.
const ALL: &str = "__all__";

fn facet_select(
    screen: &Entity<DiscoverScreen>,
    index: usize,
    id: &'static str,
    label: &'static str,
    key: FacetKey,
    options: Vec<SelectOption<String>>,
    selected: Option<String>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let state = screen.read(cx).selects[index].clone();
    let target = screen.clone();
    let select = Select::new(id, &state, options, selected.as_ref())
        .label(label)
        .on_change(move |value: &String, _, cx| {
            let picked = (value != ALL).then(|| value.clone());
            target.update(cx, |s, cx| {
                s.send(DiscoveryIntent::SetFacet(key, picked), cx);
            });
        })
        .build(focus, window, cx);
    Field::new(id, label).child(select).into_any_element()
}

fn count_for(values: &[FacetValue], value: &str) -> i64 {
    values
        .iter()
        .find(|facet| facet.value == value)
        .map_or(0, |facet| facet.count)
}

fn fixed_options(
    order: &[&str],
    labels: impl Fn(&str) -> String,
    values: &[FacetValue],
    selected: Option<&str>,
    head: &str,
) -> Vec<SelectOption<String>> {
    std::iter::once(SelectOption::new(ALL.to_owned(), head.to_owned()))
        .chain(order.iter().map(|value| {
            let count = count_for(values, value);
            SelectOption::new(value.to_string(), format!("{} ({count})", labels(value)))
                .disabled(count == 0 && selected != Some(*value))
        }))
        .collect()
}

/// Builds the facet bar, or nothing when there are no taps yet.
pub(super) fn build(
    screen: &Entity<DiscoverScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let vm = &screen.read(cx).vm;
    if !vm.has_page() || vm.tap_count() == 0 {
        return None;
    }
    let facets = vm.facets().clone();
    let selected_title = vm.facet_selection(FacetKey::GameTitle).map(str::to_owned);
    let selected_mode = vm.facet_selection(FacetKey::LoadingMode).map(str::to_owned);
    let selected_band = vm
        .facet_selection(FacetKey::Compatibility)
        .map(str::to_owned);
    let selected_tap = vm.facet_selection(FacetKey::Tap).map(str::to_owned);

    let mut title_options = vec![SelectOption::new(ALL.to_owned(), "All games")];
    let mut titles: Vec<FacetValue> = facets
        .game_titles
        .iter()
        .take(TITLE_MENU_CAP)
        .cloned()
        .collect();
    if let Some(selected) = &selected_title {
        if !titles.iter().any(|facet| &facet.value == selected) {
            titles.push(FacetValue {
                value: selected.clone(),
                count: count_for(&facets.game_titles, selected),
            });
        }
    }
    title_options.extend(titles.into_iter().map(|facet| {
        let disabled = facet.count == 0 && selected_title.as_deref() != Some(facet.value.as_str());
        SelectOption::new(
            facet.value.clone(),
            format!("{} ({})", facet.value, facet.count),
        )
        .disabled(disabled)
    }));

    let mode_options = fixed_options(
        &LOADING_MODE_ORDER,
        |value| loading_mode_label(Some(value)).to_owned(),
        &facets.loading_modes,
        selected_mode.as_deref(),
        "All modes",
    );
    let band_options = fixed_options(
        &BAND_ORDER,
        |value| band_label(value).to_owned(),
        &facets.compatibility_bands,
        selected_band.as_deref(),
        "All ratings",
    );
    let mut tap_options = vec![SelectOption::new(ALL.to_owned(), "All taps")];
    tap_options.extend(facets.taps.iter().map(|facet| {
        let disabled = facet.count == 0 && selected_tap.as_deref() != Some(facet.value.as_str());
        SelectOption::new(
            facet.value.clone(),
            format!("{} ({})", short_tap_label(&facet.value), facet.count),
        )
        .disabled(disabled)
    }));

    let selects = div()
        .flex()
        .flex_wrap()
        .gap(theme.spacing(12.0))
        .child(facet_select(
            screen,
            0,
            "discover.facet.game",
            "Game title",
            FacetKey::GameTitle,
            title_options,
            selected_title.clone(),
            focus,
            window,
            cx,
        ))
        .child(facet_select(
            screen,
            1,
            "discover.facet.mode",
            "Loading mode",
            FacetKey::LoadingMode,
            mode_options,
            selected_mode.clone(),
            focus,
            window,
            cx,
        ))
        .child(facet_select(
            screen,
            2,
            "discover.facet.band",
            "Compatibility",
            FacetKey::Compatibility,
            band_options,
            selected_band.clone(),
            focus,
            window,
            cx,
        ))
        .child(facet_select(
            screen,
            3,
            "discover.facet.tap",
            "Source tap",
            FacetKey::Tap,
            tap_options,
            selected_tap.clone(),
            focus,
            window,
            cx,
        ));

    let mut chips: Vec<(FacetKey, &'static str, String)> = Vec::new();
    if let Some(value) = &selected_title {
        chips.push((FacetKey::GameTitle, "Game", value.clone()));
    }
    if let Some(value) = &selected_mode {
        chips.push((
            FacetKey::LoadingMode,
            "Loading mode",
            loading_mode_label(Some(value)).to_owned(),
        ));
    }
    if let Some(value) = &selected_band {
        chips.push((
            FacetKey::Compatibility,
            "Compatibility",
            band_label(value).to_owned(),
        ));
    }
    if let Some(value) = &selected_tap {
        chips.push((FacetKey::Tap, "Tap", short_tap_label(value)));
    }

    let mut bar = div()
        .flex()
        .flex_col()
        .gap(theme.spacing(8.0))
        .child(selects);
    if !chips.is_empty() {
        let mut row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(theme.spacing(8.0));
        for (key, dimension, display) in chips {
            let target = screen.clone();
            let label = format!("{dimension}: {display}");
            let remove = chip(
                theme,
                format!("discover.chip.{dimension}"),
                label.clone(),
                true,
                false,
                vec![div().child(label).into_any_element()],
            )
            .on_activate(move |_, cx| {
                target.update(cx, |s, cx| s.send(DiscoveryIntent::SetFacet(key, None), cx));
            })
            .build(focus, window, cx);
            row = row.child(remove);
        }
        // Classic shows Clear all from two active filters.
        let show_clear = {
            let vm = &screen.read(cx).vm;
            [
                FacetKey::GameTitle,
                FacetKey::LoadingMode,
                FacetKey::Compatibility,
                FacetKey::Tap,
            ]
            .iter()
            .filter(|key| vm.facet_selection(**key).is_some())
            .count()
                >= 2
        };
        if show_clear {
            let target = screen.clone();
            row = row.child(
                button(
                    theme,
                    "discover.facet.clear",
                    "Clear all",
                    ButtonVariant::Ghost,
                    false,
                )
                .on_activate(move |_, cx| {
                    target.update(cx, |s, cx| s.send(DiscoveryIntent::ClearFilters, cx));
                })
                .build(focus, window, cx),
            );
        }
        bar = bar.child(row);
    }
    Some(bar.into_any_element())
}
