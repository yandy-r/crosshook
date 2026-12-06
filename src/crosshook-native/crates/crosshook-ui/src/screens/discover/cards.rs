//! The catalog section (Classic `DiscoveryCatalogSection` +
//! `DiscoveryResultCard`): search input, facet bar, degraded banner, the
//! virtual result list and the show-more button. Untrusted text is
//! sanitized; source URLs open only through the allow-listed link seam.

use std::rc::Rc;

use crosshook_view_model::discovery::{
    band_label, compatibility_band, loading_mode_label, CatalogEntry, DiscoveryIntent,
};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::form::{Field, TextInput};
use crosshook_widgets::r#virtual::{ItemContext, VirtualList};
use crosshook_widgets::text::sanitize;
use crosshook_widgets::theme::styles as theme_styles;
use crosshook_widgets::theme::styles::{ButtonVariant, TextRole, Tone};
use crosshook_widgets::theme::{ColorToken, LengthToken, Theme};
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, Entity, InteractiveElement as _,
    IntoElement as _, ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window,
};

use super::controls::{button, muted, pill, section};
use super::{degraded_banner, DiscoverScreen, LIST_HEIGHT, SEARCH_ID};
use crate::platform::links::open_link;

/// Focus id of the result list.
pub const LIST_ID: &str = "discover.results";
/// Focus id of the show-more button.
pub const SHOW_MORE_ID: &str = "discover.show-more";

fn clean(text: &str) -> String {
    sanitize(text, 200, "")
}

/// The catalog section.
pub(super) fn catalog_section(
    screen: &Entity<DiscoverScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let vm = &screen.read(cx).vm;
    let (loading, total, taps, no_taps, degraded, filtered) = (
        vm.loading(),
        vm.total_count(),
        vm.tap_count(),
        vm.has_page() && vm.tap_count() == 0,
        vm.degraded(),
        vm.has_active_filters(),
    );
    let count_text = if loading {
        "Loading trainer catalog…".to_owned()
    } else if total > 0 {
        let base = format!(
            "{total} trainer profile{}",
            if total == 1 { "" } else { "s" }
        );
        if filtered {
            base
        } else {
            format!(
                "{base} across {taps} tap{}",
                if taps == 1 { "" } else { "s" }
            )
        }
    } else {
        String::new()
    };

    let mut body = div().flex().flex_col().gap(theme.spacing(8.0));
    // Search input.
    let input = screen.read(cx).search_input.clone();
    let value = screen.read(cx).vm.search_text().to_owned();
    let target = screen.clone();
    let search = TextInput::new(SEARCH_ID, &input, value)
        .label("Search trainer catalog")
        .placeholder("Search games or trainers...")
        .on_change(move |text, _, cx| {
            target.update(cx, |s, cx| s.send(DiscoveryIntent::SearchChanged(text), cx));
        })
        .build(focus, window, cx);
    body = body.child(Field::new(SEARCH_ID, "Search trainer catalog").child(search));

    if let Some(bar) = super::facets::build(screen, theme, focus, window, cx) {
        body = body.child(bar);
    }
    if degraded {
        body = body.child(degraded_banner(theme));
    }
    if !count_text.is_empty() {
        body = body.child(muted(theme, count_text));
    }
    body = body.child(results(screen, theme, no_taps, focus, window, cx));
    section(
        theme,
        "Trainer Catalog",
        None,
        Vec::new(),
        body.into_any_element(),
    )
}

fn results(
    screen: &Entity<DiscoverScreen>,
    theme: &Theme,
    no_taps: bool,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let vm = &screen.read(cx).vm;
    if no_taps {
        return div()
            .flex()
            .flex_col()
            .gap(theme.spacing(4.0))
            .child(muted(theme, "No community taps are synced yet."))
            .child(muted(
                theme,
                "Check the online results below, or add community taps with trainer-sources.json manifests for local discovery.",
            ))
            .into_any_element();
    }
    if vm.has_page() && vm.total_count() == 0 && !vm.loading() {
        return div()
            .flex()
            .flex_col()
            .gap(theme.spacing(4.0))
            .child(muted(theme, "No trainers match the current filters."))
            .child(muted(
                theme,
                "Clear the search or remove active filters to widen the catalog.",
            ))
            .into_any_element();
    }
    let entries: Rc<Vec<CatalogEntry>> = Rc::new(vm.entries().to_vec());
    if entries.is_empty() {
        return muted(
            theme,
            if vm.loading() {
                "Loading trainer catalog…"
            } else {
                "No trainers yet."
            },
        );
    }
    let state = screen.read(cx).list.clone();
    state.set_count(entries.len());
    let render_entries = entries.clone();
    let render_screen = screen.clone();
    let render_theme = theme.clone();
    let render = move |ctx: ItemContext, _: &mut Window, _: &mut App| -> AnyElement {
        match render_entries.get(ctx.index) {
            Some(entry) => item(
                &render_screen,
                &render_theme,
                entry,
                &ctx,
                render_entries.len(),
            ),
            None => div().into_any_element(),
        }
    };
    let activate_entries = entries.clone();
    let activate_screen = screen.clone();
    let list = VirtualList::new(LIST_ID, "Trainer catalog results", &state, render)
        .on_activate(move |index, _, cx| {
            if let Some(entry) = activate_entries.get(index) {
                let key = entry.key();
                activate_screen.update(cx, |s, cx| {
                    s.send(DiscoveryIntent::SelectEntry(key), cx);
                });
            }
        })
        .build(focus, window, cx);
    let mut column = div()
        .flex()
        .flex_col()
        .gap(theme.spacing(8.0))
        .child(div().h(theme.scaled(LIST_HEIGHT)).child(list));
    // Show more (Classic `DiscoveryShowMoreButton`).
    let vm = &screen.read(cx).vm;
    if vm.can_show_more() {
        let target = screen.clone();
        let shown = vm.entries().len();
        let total = vm.total_count();
        column = column.child(
            button(
                theme,
                SHOW_MORE_ID,
                format!("Show more ({shown} of {total})"),
                ButtonVariant::Secondary,
                false,
            )
            .on_activate(move |_, cx| {
                target.update(cx, |s, cx| s.send(DiscoveryIntent::ShowMore, cx));
            })
            .build(focus, window, cx),
        );
    }
    column.into_any_element()
}

fn item(
    screen: &Entity<DiscoverScreen>,
    theme: &Theme,
    entry: &CatalogEntry,
    ctx: &ItemContext,
    count: usize,
) -> AnyElement {
    let band = compatibility_band(entry.compatibility_rating.as_deref());
    let game = clean(entry.game_label());
    let label = format!(
        "{game}, {}, {}",
        band_label(band),
        loading_mode_label(entry.trainer_loading_mode.as_deref())
    );
    let mut info = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(theme.spacing(2.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(theme.spacing(8.0))
                .child(
                    theme_styles::text(theme, TextRole::Body)
                        .apply(div())
                        .truncate()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(game.clone()),
                )
                .child(pill(theme, Tone::Neutral, band_label(band))),
        );
    if let Some(trainer) = &entry.trainer_name {
        info = info.child(
            theme_styles::text(theme, TextRole::Caption)
                .apply(div())
                .child(clean(&format!(
                    "Trainer: {trainer}{}",
                    entry
                        .trainer_version
                        .as_deref()
                        .map(|v| format!(" ({v})"))
                        .unwrap_or_default()
                ))),
        );
    }
    info = info.child(
        theme_styles::text(theme, TextRole::Caption)
            .apply(div())
            .child(format!(
                "Loading mode: {}",
                loading_mode_label(entry.trainer_loading_mode.as_deref())
            )),
    );

    let mut actions = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(theme.spacing(8.0));
    if let Some(source) = entry.sources.first() {
        let url = source.source_url.clone();
        let target_screen = screen.clone();
        // The button element: clicking opens through the allow-list seam.
        let open = theme_styles::button(
            theme,
            ButtonVariant::Secondary,
            crosshook_widgets::theme::styles::ButtonSize::Compact,
        )
        .apply(
            div().id(gpui::ElementId::NamedInteger(
                "discover.get-trainer".into(),
                ctx.index as u64,
            )),
            true,
        )
        .flex()
        .items_center()
        .role(gpui::Role::Button)
        .aria_label(format!("Get Trainer for {game}"))
        .on_click(move |_, window, cx| {
            let (links, overlays) = target_screen.read(cx).links_and_overlays();
            open_link(links, &overlays, url.clone(), cx).detach();
            let _ = window;
        })
        .child("Get Trainer");
        actions = actions.child(open);
    }
    if !entry.manifest_path.is_empty() {
        let key = entry.key();
        let target = screen.clone();
        let select = theme_styles::button(
            theme,
            ButtonVariant::Primary,
            crosshook_widgets::theme::styles::ButtonSize::Compact,
        )
        .apply(
            div().id(gpui::ElementId::NamedInteger(
                "discover.select".into(),
                ctx.index as u64,
            )),
            true,
        )
        .flex()
        .items_center()
        .role(gpui::Role::Button)
        .aria_label(format!("Select {game}"))
        .on_click(move |_, _, cx| {
            let key = key.clone();
            target.update(cx, |s, cx| s.send(DiscoveryIntent::SelectEntry(key), cx));
        })
        .child("Select");
        actions = actions.child(select);
    }

    div()
        .id(gpui::ElementId::NamedInteger(
            "discover.results.item".into(),
            ctx.index as u64,
        ))
        .size_full()
        .py(theme.spacing(4.0))
        .role(gpui::Role::ListItem)
        .aria_label(label)
        .aria_position_in_set(ctx.index + 1)
        .aria_size_of_set(count)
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
                .px(theme.spacing(12.0))
                .rounded(theme.length(LengthToken::RadiusMd))
                .bg(theme.color(ColorToken::Surface))
                .border(theme.scaled(1.0))
                .border_color(theme.color(if ctx.focused {
                    ColorToken::Accent
                } else {
                    ColorToken::BorderMuted
                }))
                .child(info)
                .child(actions),
        )
        .into_any_element()
}
