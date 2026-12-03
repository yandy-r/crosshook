//! External search results (Classic `ExternalResultsSection`) and external
//! source management. In offline mode the service serves cache only and
//! answers `Unavailable` with nothing cached; that error is shown here with
//! the cached catalog still usable above.

use crosshook_view_model::discovery::DiscoveryIntent;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::form::{Field, TextInput};
use crosshook_widgets::text::sanitize;
use crosshook_widgets::theme::styles::ButtonVariant;
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, Entity, IntoElement as _, ParentElement as _, Styled as _, Window,
};

use super::controls::{banner, button, chip, muted, section};
use super::DiscoverScreen;
use crate::platform::links::open_link;
use crosshook_widgets::theme::styles::Tone;

fn clean(text: &str) -> String {
    sanitize(text, 200, "")
}

/// The external results section; renders nothing before the first search.
pub(super) fn external_section(
    screen: &Entity<DiscoverScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (external, external_loading, external_error) = {
        let vm = &screen.read(cx).vm;
        (
            vm.external().cloned(),
            vm.external_loading(),
            vm.external_error().map(str::to_owned),
        )
    };
    let mut body = div().flex().flex_col().gap(theme.spacing(8.0));
    if let Some(response) = external {
        if response.cached {
            if let Some(age) = response.cache_age_secs {
                body = body.child(muted(
                    theme,
                    format!("Results from cache, {} min ago", age / 60),
                ));
            }
        }
        if response.is_stale {
            body = body.child(muted(theme, "Results may be outdated"));
        }
        if response.offline {
            body = body.child(offline_banner(screen, theme, focus, window, cx));
        }
        if response.results.is_empty() && !response.offline {
            body = body.child(muted(theme, "No external trainers found."));
        }
        for result in &response.results {
            let url = result.source_url.clone();
            let target = screen.clone();
            let view = button(
                theme,
                format!("discover.external.{}", result.source),
                format!("View on {}", clean(&result.source_name)),
                ButtonVariant::Secondary,
                false,
            )
            .on_activate(move |_, cx| {
                let (links, overlays) = target.read(cx).links_and_overlays();
                open_link(links, &overlays, url.clone(), cx).detach();
            })
            .build(focus, window, cx);
            let mut row = div()
                .flex()
                .items_center()
                .gap(theme.spacing(12.0))
                .child(muted(theme, clean(&result.game_name)))
                .child(view);
            if let Some(date) = &result.pub_date {
                row = row.child(muted(theme, format!("Published: {}", clean(date))));
            }
            body = body.child(row);
        }
    }
    if external_loading {
        body = body.child(muted(theme, "Searching online sources…"));
    }
    if let Some(error) = external_error {
        body = body.child(banner(theme, Tone::Warning, clean(&error), Vec::new()));
        body = body.child(offline_banner(screen, theme, focus, window, cx));
    }
    section(
        theme,
        "External results",
        None,
        Vec::new(),
        body.into_any_element(),
    )
}

fn offline_banner(
    screen: &Entity<DiscoverScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let target = screen.clone();
    let retry = button(
        theme,
        "discover.external.retry",
        "Retry",
        ButtonVariant::Ghost,
        false,
    )
    .on_activate(move |_, cx| {
        target.update(cx, |s, cx| s.send(DiscoveryIntent::RetryExternal, cx));
    })
    .build(focus, window, cx);
    banner(
        theme,
        Tone::Warning,
        "Online search unavailable. Showing local results only.",
        vec![retry],
    )
}

/// Source management: enable/disable chips, Remove, and an add form.
pub(super) fn sources_section(
    screen: &Entity<DiscoverScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let sources = screen.read(cx).vm.sources().to_vec();
    let mut body = div().flex().flex_col().gap(theme.spacing(8.0));
    if sources.is_empty() {
        body = body.child(muted(theme, "No external sources configured."));
    }
    for source in &sources {
        let target = screen.clone();
        let id = source.source_id.clone();
        let toggle = chip(
            theme,
            format!("discover.source.{}.toggle", source.source_id),
            source.display_name.clone(),
            source.enabled,
            false,
            vec![div().child(clean(&source.display_name)).into_any_element()],
        )
        .on_activate({
            let id = id.clone();
            let enabled = source.enabled;
            move |_, cx| {
                let id = id.clone();
                target.update(cx, |s, cx| {
                    s.send(DiscoveryIntent::SetSourceEnabled(id, !enabled), cx);
                });
            }
        })
        .build(focus, window, cx);
        let target = screen.clone();
        let remove_id = source.source_id.clone();
        let remove = button(
            theme,
            format!("discover.source.{}.remove", source.source_id),
            "Remove",
            ButtonVariant::Ghost,
            false,
        )
        .on_activate(move |_, cx| {
            let id = remove_id.clone();
            target.update(cx, |s, cx| s.send(DiscoveryIntent::RemoveSource(id), cx));
        })
        .build(focus, window, cx);
        let _ = id;
        body = body.child(
            div()
                .flex()
                .items_center()
                .gap(theme.spacing(8.0))
                .child(toggle)
                .child(muted(theme, clean(&source.base_url)))
                .child(remove),
        );
    }

    // Add form: name + https base URL (validated in the view-model).
    let (name_input, url_input, name_value, url_value) = {
        let s = screen.read(cx);
        (
            s.source_name_input.clone(),
            s.source_url_input.clone(),
            s.source_name.clone(),
            s.source_url.clone(),
        )
    };
    let target = screen.clone();
    let name_field = TextInput::new("discover.source.name", &name_input, name_value)
        .label("Source name")
        .placeholder("Source name")
        .on_change(move |text, _, cx| {
            target.update(cx, |s, cx| {
                s.source_name = text;
                cx.notify();
            });
        })
        .build(focus, window, cx);
    let target = screen.clone();
    let url_field = TextInput::new("discover.source.url", &url_input, url_value)
        .label("Source URL (https)")
        .placeholder("https://…")
        .on_change(move |text, _, cx| {
            target.update(cx, |s, cx| {
                s.source_url = text;
                cx.notify();
            });
        })
        .build(focus, window, cx);
    let target = screen.clone();
    let add = button(
        theme,
        "discover.source.add",
        "Add source",
        ButtonVariant::Secondary,
        false,
    )
    .on_activate(move |_, cx| {
        target.update(cx, |s, cx| {
            let (display_name, base_url) = (s.source_name.clone(), s.source_url.clone());
            s.send(
                DiscoveryIntent::AddSource {
                    display_name,
                    base_url,
                },
                cx,
            );
        });
    })
    .build(focus, window, cx);
    body = body
        .child(Field::new("discover.source.name", "Source name").child(name_field))
        .child(Field::new("discover.source.url", "Source URL (https)").child(url_field))
        .child(add);
    section(
        theme,
        "External sources",
        Some(sources.len()),
        Vec::new(),
        body.into_any_element(),
    )
}
