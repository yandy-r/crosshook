//! Drawing the Proton tab: the catalog panel's header and pills, then the Catalog source,
//! Available versions and Installed versions sections.
//!
//! Catalog tags and installed directory names are untrusted text: they are flattened with
//! `one_line` before they are drawn or named.

use crosshook_view_model::compatibility::proton::{
    CatalogSource, Outcome, ProtonVersionsIntent as Intent,
};
use crosshook_widgets::collapsible::CollapsibleSection;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::parts::{alert_line, pill, status_line, text_line};
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{self, ButtonVariant, SurfaceKind, TextRole, Tone};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, Entity, InteractiveElement as _, IntoElement as _, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window,
};

use super::super::header::Panel;
use super::available::available_body;
use super::installed::installed_body;
use super::ProtonVersionsPanel;
use crate::screens::proton_manager::controls::{button, chip};

/// Focus id of the release list (one stop: arrows move, Enter installs the cursor row).
pub const LIST_ID: &str = "compatibility.proton.versions";
/// Focus id of the Refresh catalog button.
pub const REFRESH_ID: &str = "compatibility.proton.refresh";
/// Focus id prefix of the source toggles (`.0`, `.1`).
pub const SOURCE_ID: &str = "compatibility.proton.source";
/// Longest tag or directory name drawn.
pub(super) const NAME_MAX: usize = 120;

/// The tab's body.
pub(in crate::screens::compatibility) fn panel(
    screen: &Entity<ProtonVersionsPanel>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (installed_count, target, source, open) = {
        let view = screen.read(cx);
        let vm = &view.vm;
        (
            vm.manager().installs().len(),
            vm.target().map(|root| root.display.clone()),
            vm.source(),
            [view.catalog_open, view.available_open, view.installed_open],
        )
    };
    let pills = div()
        .flex()
        .flex_wrap()
        .gap(theme.spacing(8.0))
        .child(pill(
            theme,
            "compatibility.proton.target",
            &match target {
                Some(display) => format!("Target: {}", one_line(&display, 240)),
                None => "Target: no writable install root".into(),
            },
            Tone::Neutral,
            cx,
        ))
        .child(pill(
            theme,
            "compatibility.proton.source-pill",
            &format!("Source: {}", source.label()),
            Tone::Neutral,
            cx,
        ));
    let catalog = section(
        screen,
        "compatibility.proton.section.catalog",
        "Catalog source",
        open[0],
        |panel, open| panel.catalog_open = open,
        catalog_body,
        |id| {
            id.starts_with(SOURCE_ID)
                || id.starts_with("compatibility.proton.dismiss")
                || id == REFRESH_ID
        },
        theme,
        focus,
        window,
        cx,
    );
    let available = section(
        screen,
        "compatibility.proton.section.available",
        "Available versions",
        open[1],
        |panel, open| panel.available_open = open,
        available_body,
        |id| id == LIST_ID,
        theme,
        focus,
        window,
        cx,
    );
    let installed = section(
        screen,
        "compatibility.proton.section.installed",
        "Installed versions",
        open[2],
        |panel, open| panel.installed_open = open,
        installed_body,
        |_| false,
        theme,
        focus,
        window,
        cx,
    );
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(12.0))
        .child(
            Panel::new(
                "compatibility.proton",
                "Proton runtime catalog",
                "Install compatibility tools without leaving Compatibility",
                "Browse provider catalogs, keep tab-local install state mounted, and install \
                 releases into Steam's default compatibility tools directory.",
            )
            .action(pill(
                theme,
                "compatibility.proton.count",
                &format!("{installed_count} installed"),
                Tone::Neutral,
                cx,
            ))
            .body(pills.into_any_element())
            .build(theme),
        )
        .child(catalog)
        .child(available)
        .child(installed)
        .into_any_element()
}

type Body =
    fn(&Entity<ProtonVersionsPanel>, &Theme, &mut FocusLayer, &mut Window, &mut App) -> AnyElement;

/// A collapsible section on a panel surface; its open state lives in the entity.
#[allow(clippy::too_many_arguments)] // Every argument is a distinct input of one section.
fn section(
    screen: &Entity<ProtonVersionsPanel>,
    id: &'static str,
    title: &'static str,
    open: bool,
    store: fn(&mut ProtonVersionsPanel, bool),
    body: Body,
    holds: fn(&str) -> bool,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let content = CollapsibleSection::new(id, title)
        .expanded(open)
        .on_toggle({
            let weak = screen.downgrade();
            move |open, _, cx| {
                _ = weak.update(cx, |panel, cx| {
                    store(panel, open);
                    cx.notify();
                });
            }
        })
        .body({
            let (screen, theme) = (screen.clone(), theme.clone());
            move |focus, window, cx| body(&screen, &theme, focus, window, cx)
        })
        .body_holds(move |id| holds(id.as_str()))
        .build(focus, window, cx);
    styles::surface(theme, SurfaceKind::Panel)
        .apply(div())
        .child(content)
        .into_any_element()
}

pub(super) fn send(screen: &Entity<ProtonVersionsPanel>, intent: Intent, cx: &mut App) {
    screen.update(cx, |panel, cx| panel.send(intent, cx));
}

/// The source toggles, the cache, error and outcome lines, and Refresh catalog.
fn catalog_body(
    screen: &Entity<ProtonVersionsPanel>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (source, loading, cache, error, load_errors, refusal, outcomes) = {
        let vm = &screen.read(cx).vm;
        (
            vm.source(),
            vm.catalog_loading(),
            vm.cache_line(),
            vm.catalog_error().map(str::to_owned),
            vm.load_errors().map(str::to_owned).collect::<Vec<_>>(),
            vm.refusal().map(str::to_owned),
            vm.outcomes(),
        )
    };
    let toggles: Vec<AnyElement> = CatalogSource::ALL
        .into_iter()
        .enumerate()
        .map(|(index, option)| {
            let target = screen.clone();
            let label = option.label();
            chip(
                theme,
                format!("{SOURCE_ID}.{index}"),
                label,
                option == source,
                false,
                vec![div().child(label).into_any_element()],
            )
            .on_activate(move |_, cx| send(&target, Intent::PickSource(option), cx))
            .build(focus, window, cx)
        })
        .collect();
    let group = div()
        .id("compatibility.proton.source-group")
        .role(gpui::Role::Group)
        .aria_label("Catalog source")
        .flex()
        .flex_col()
        .gap(theme.spacing(6.0))
        .child(text_line(theme, TextRole::Eyebrow, "Catalog source"))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(theme.spacing(8.0))
                .children(toggles),
        );
    let mut lines: Vec<AnyElement> = Vec::new();
    if let Some(cache) = cache {
        lines.push(status_line(theme, "compatibility.proton.cache", cache, cx));
    }
    if let Some(error) = error {
        let text = format!("Failed to load versions: {}", one_line(&error, 240));
        lines.push(alert_line(theme, "compatibility.proton.error", &text, cx));
    }
    for (index, message) in load_errors.iter().enumerate() {
        let text = one_line(message, 240);
        lines.push(alert_line(
            theme,
            ("compatibility.proton.load-error", index),
            &text,
            cx,
        ));
    }
    if let Some(refusal) = refusal {
        let target = screen.clone();
        let dismiss = button(
            theme,
            "compatibility.proton.dismiss-refusal",
            "Dismiss",
            ButtonVariant::Ghost,
            false,
        )
        .on_activate(move |_, cx| send(&target, Intent::DismissRefusal, cx))
        .build(focus, window, cx);
        let line = alert_line(
            theme,
            "compatibility.proton.refusal",
            &one_line(&refusal, 240),
            cx,
        );
        lines.push(result_row(theme, line, dismiss));
    }
    for (index, outcome) in outcomes.into_iter().enumerate() {
        lines.push(outcome_row(
            screen, theme, index, outcome, focus, window, cx,
        ));
    }
    let target = screen.clone();
    let refresh = button(
        theme,
        REFRESH_ID,
        if loading {
            "Refreshing…"
        } else {
            "Refresh catalog"
        },
        ButtonVariant::Ghost,
        loading,
    )
    .on_activate(move |_, cx| send(&target, Intent::Refresh, cx))
    .build(focus, window, cx);
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(10.0))
        .child(group)
        .children(lines)
        .child(div().flex().child(refresh))
        .into_any_element()
}

fn outcome_row(
    screen: &Entity<ProtonVersionsPanel>,
    theme: &Theme,
    index: usize,
    outcome: Outcome,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let text = one_line(&outcome.text, 240);
    let line = if outcome.success {
        status_line(theme, ("compatibility.proton.outcome", index), &text, cx)
    } else {
        alert_line(theme, ("compatibility.proton.outcome", index), &text, cx)
    };
    let target = screen.clone();
    let op_id = outcome.op_id;
    let dismiss = button(
        theme,
        format!("compatibility.proton.dismiss.{index}"),
        "Dismiss",
        ButtonVariant::Ghost,
        false,
    )
    .on_activate(move |_, cx| send(&target, Intent::Dismiss(op_id.clone()), cx))
    .build(focus, window, cx);
    result_row(theme, line, dismiss)
}

fn result_row(theme: &Theme, line: AnyElement, dismiss: AnyElement) -> AnyElement {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(theme.spacing(8.0))
        .child(div().flex_1().min_w_0().child(line))
        .child(dismiss)
        .into_any_element()
}
