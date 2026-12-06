use std::hash::{DefaultHasher, Hash, Hasher};

use crosshook_view_model::community::browse::{Facet, Filters, Intent, Row};
use crosshook_widgets::a11y::Region;
use crosshook_widgets::focus::{A11y, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::form::{Field, Select, SelectOption, TextInput};
use crosshook_widgets::r#virtual::{ItemContext, VirtualList};
use crosshook_widgets::text::sanitize;
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, Tone};
use crosshook_widgets::theme::{ColorToken, LengthToken, Theme};
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, Entity, InteractiveElement as _,
    IntoElement as _, ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window,
};

use super::{BrowseScreen, ProfileChosen, ROW_HEIGHT};
use crate::screens::community::build_taps;

/// Draw Community Browse and register its controls in the content focus zone.
pub fn build_community(
    screen: &Entity<BrowseScreen>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let view = screen.read(cx);
    let taps = view.taps.clone();
    let rows = view.model.rows.clone();
    let total = view.model.total;
    let degraded = view.model.degraded;
    let stale = view.model.offline || view.cached_sync || degraded;
    let loading = view.model.loading();
    let error = view.model.error.as_ref().map(|error| error.message.clone());
    let state = view.rows.clone();
    state.set_row_height(theme.scaled(ROW_HEIGHT));

    let search = TextInput::new(
        "community.search",
        &view.search,
        view.model.filters.text.clone(),
    )
    .label("Search profiles")
    .placeholder("Game or trainer name")
    .on_change({
        let screen = screen.downgrade();
        move |text, _, cx| {
            _ = screen.update(cx, |screen, cx| {
                let mut filters = screen.model.filters.clone();
                filters.text = text;
                screen.send(Intent::Filter(filters), cx);
            });
        }
    })
    .build(focus, window, cx);
    let refresh = action(
        &theme,
        screen,
        "community.refresh",
        "Refresh index",
        Intent::Refresh,
        loading,
    )
    .build(focus, window, cx);
    let facets: Vec<_> = FACETS
        .iter()
        .map(|facet| build_facet(screen, facet, focus, window, cx))
        .collect();
    let panel = build_taps(&taps, focus, window, cx);
    let more = (rows.len() < total).then(|| {
        action(
            &theme,
            screen,
            "community.more",
            "Load more",
            Intent::More,
            loading,
        )
        .build(focus, window, cx)
    });
    let status = if let Some(message) = error {
        message
    } else if loading {
        "Loading community profiles…".to_owned()
    } else if total == 0 {
        "No matching community profiles".to_owned()
    } else {
        format!("{} of {total} profiles loaded", rows.len())
    };
    let cached = if degraded {
        "Cached profiles from local tap checkouts"
    } else {
        "Cached profiles · Results may be stale"
    };
    let list = (!rows.is_empty()).then(|| {
        let render_rows = rows.clone();
        let render_theme = theme.clone();
        let list = VirtualList::new(
            "community.results",
            "Community profiles",
            &state,
            move |ctx, _, _| {
                render_rows.get(ctx.index).map_or_else(
                    || div().into_any_element(),
                    |profile| row(profile, ctx, total, &render_theme),
                )
            },
        )
        .on_activate({
            let screen = screen.downgrade();
            let visible_rows = rows.clone();
            move |index, _, cx| {
                _ = screen.update(cx, |screen, cx| {
                    let path = visible_rows
                        .get(index)
                        .zip(screen.model.rows.get(index))
                        .filter(|(visible, current)| visible.key == current.key)
                        .and_then(|(_, current)| current.manifest.clone());
                    if let Some(path) = path {
                        cx.emit(ProfileChosen(path));
                    }
                });
            }
        })
        .build(focus, window, cx);
        div().h(theme.scaled(320.)).child(list).into_any_element()
    });
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(12.0))
        .child(panel)
        .child(
            div()
                .flex()
                .items_end()
                .gap(theme.spacing(8.0))
                .child(
                    div()
                        .flex_1()
                        .child(Field::new("community.search", "Search profiles").child(search)),
                )
                .child(refresh),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(theme.spacing(8.0))
                .children(facets),
        )
        .when(stale, |view| {
            view.child(
                Region::Status.named(
                    styles::tone(&theme, Tone::Warning)
                        .apply(div().id("community.cached"))
                        .px(theme.spacing(8.0))
                        .child(cached),
                    cached,
                    cx,
                ),
            )
        })
        .child(Region::Status.named(
            div().id("community.status").child(status.clone()),
            status,
            cx,
        ))
        .children(list)
        .children(more)
        .into_any_element()
}

fn action(
    theme: &Theme,
    screen: &Entity<BrowseScreen>,
    id: &'static str,
    label: &'static str,
    intent: Intent,
    disabled: bool,
) -> Focusable {
    let face = styles::button(theme, ButtonVariant::Secondary, ButtonSize::Compact)
        .apply(div().id("button-face"), !disabled)
        .flex()
        .items_center()
        .justify_center()
        .min_h(theme.length(LengthToken::TouchTargetMin))
        .when(disabled, |el| el.opacity(0.5))
        .child(label);
    let screen = screen.downgrade();
    Focusable::new(id, Zone::Content, A11y::new(Role::Button, label), face)
        .disabled(disabled)
        .on_activate(move |_, cx| {
            _ = screen.update(cx, |screen, cx| screen.send(intent.clone(), cx));
        })
}

struct FacetControl {
    id: &'static str,
    title: &'static str,
    state: fn(&BrowseScreen) -> &Entity<crosshook_widgets::form::SelectState>,
    values: fn(&BrowseScreen) -> &[Facet],
    selected: for<'a> fn(&'a mut Filters) -> &'a mut Option<String>,
    label: fn(&str) -> String,
}

const FACETS: [FacetControl; 4] = [
    FacetControl {
        id: "community.game",
        title: "Game",
        state: |screen| &screen.game,
        values: |screen| &screen.model.facets.games,
        selected: |filters| &mut filters.game,
        label: |value| sanitize(value, 72, "Unknown game"),
    },
    FacetControl {
        id: "community.compatibility",
        title: "Compatibility",
        state: |screen| &screen.compatibility,
        values: |screen| &screen.model.facets.compatibility,
        selected: |filters| &mut filters.compatibility,
        label: |value| compatibility(Some(value)).0.to_owned(),
    },
    FacetControl {
        id: "community.loading-mode",
        title: "Trainer loading",
        state: |screen| &screen.loading_mode,
        values: |screen| &screen.model.facets.loading_modes,
        selected: |filters| &mut filters.loading_mode,
        label: |value| loading_mode(Some(value)).to_owned(),
    },
    FacetControl {
        id: "community.tap-filter",
        title: "Tap",
        state: |screen| &screen.tap_filter,
        values: |screen| &screen.model.facets.taps,
        selected: |filters| &mut filters.tap,
        label: |value| sanitize(value, 72, "Unknown repository"),
    },
];

fn build_facet(
    screen: &Entity<BrowseScreen>,
    facet: &FacetControl,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let view = screen.read(cx);
    let mut filters = view.model.filters.clone();
    let selected_field = facet.selected;
    let selected = selected_field(&mut filters).clone();
    let mut options = vec![SelectOption::new(None, "All")];
    options.extend((facet.values)(view).iter().map(|value| {
        SelectOption::new(
            Some(value.value.clone()),
            format!("{} ({})", (facet.label)(&value.value), value.count),
        )
    }));
    if let Some(value) = selected
        .as_ref()
        .filter(|_| !options.iter().any(|option| option.value == selected))
    {
        options.push(SelectOption::new(Some(value.clone()), (facet.label)(value)));
    }
    let weak = screen.downgrade();
    let select = Select::new(facet.id, (facet.state)(view), options, Some(&selected))
        .label(facet.title)
        .on_change(move |value, _, cx| {
            _ = weak.update(cx, |screen, cx| {
                let mut filters = screen.model.filters.clone();
                *selected_field(&mut filters) = value.clone();
                screen.send(Intent::Filter(filters), cx);
            });
        })
        .build(focus, window, cx);
    Field::new(facet.id, facet.title)
        .child(select)
        .into_any_element()
}

fn row(profile: &Row, ctx: ItemContext, total: usize, theme: &Theme) -> AnyElement {
    let mut id = DefaultHasher::new();
    profile.key.hash(&mut id);
    let title = sanitize(&profile.title, 120, "Untitled profile");
    let trainer = profile
        .trainer
        .as_deref()
        .map(|name| sanitize(name, 100, "Trainer"));
    let (rating, tone) = compatibility(profile.compatibility.as_deref());
    let mode = loading_mode(profile.loading_mode.as_deref());
    let importable = profile.manifest.is_some();
    let action = if importable { ", Import profile" } else { "" };
    let accessible = format!("{title}, {rating}, {mode}{action}");
    div()
        .id(gpui::ElementId::NamedInteger(
            "community.row".into(),
            id.finish(),
        ))
        .debug_selector(move || format!("community.row.{}", ctx.index))
        .size_full()
        .role(gpui::Role::ListItem)
        .aria_label(accessible)
        .aria_position_in_set(ctx.index + 1)
        .aria_size_of_set(total)
        .when(
            ctx.focused,
            gpui::StatefulInteractiveElement::aria_active_descendant,
        )
        .child(
            div()
                .size_full()
                .flex()
                .items_center()
                .gap(theme.spacing(12.0))
                .px(theme.spacing(10.0))
                .py(theme.spacing(4.0))
                .bg(theme.color(if ctx.cursor {
                    ColorToken::AccentSoft
                } else {
                    ColorToken::Surface
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(div().truncate().child(title))
                        .children(trainer.map(|name| {
                            div()
                                .truncate()
                                .text_color(theme.color(ColorToken::TextMuted))
                                .child(name)
                        })),
                )
                .child(
                    styles::tone(theme, tone)
                        .apply(div())
                        .px(theme.spacing(8.0))
                        .rounded_full()
                        .child(rating),
                )
                .child(
                    div()
                        .text_color(theme.color(ColorToken::TextMuted))
                        .child(mode),
                )
                .when(importable, |row| {
                    row.child(
                        // A label, not a control: the row itself activates the import.
                        styles::button(theme, ButtonVariant::Secondary, ButtonSize::Compact)
                            .apply(div().id("button-face"), false)
                            .child("Import"),
                    )
                }),
        )
        .into_any_element()
}

fn compatibility(value: Option<&str>) -> (&'static str, Tone) {
    match value {
        Some("platinum") => ("Platinum", Tone::Accent),
        Some("working") => ("Working", Tone::Success),
        Some("partial") => ("Partial", Tone::Warning),
        Some("broken") => ("Broken", Tone::Danger),
        _ => ("Unknown", Tone::Neutral),
    }
}

fn loading_mode(value: Option<&str>) -> &'static str {
    match value {
        Some("source_directory") => "Source directory",
        Some("copy_to_prefix") => "Copy to prefix",
        _ => "Unknown loading mode",
    }
}
