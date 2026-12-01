//! The Library inspector, populated from the selected card and its async reads.

use crosshook_view_model::library::selection::LaunchRow;
use crosshook_view_model::library::LibraryIntent;
use crosshook_widgets::focus::{A11y, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, AnyElement, App, Div, Entity, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Stateful, StatefulInteractiveElement as _, Styled as _, Window,
};

use super::{card, menu, DetailTab, LibraryScreen};

pub(crate) fn build(
    screen: &Entity<LibraryScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let view = screen.read(cx);
    let scroll = &view.rails.inspector_scroll;
    focus.track_scroll(scroll, |id| id.as_str().starts_with("library.inspector."));
    let rail = frame(theme, "library.inspector", "Game inspector").track_scroll(scroll);
    let Some(selected) = view.vm.selected() else {
        return rail
            .child(muted(theme, "Select a game to see details"))
            .into_any_element();
    };
    let name = selected.name.clone();
    let display_name = card::display_name(selected).to_owned();
    let favorite = selected.is_favorite;
    let steam = if selected.steam_app_id.is_empty() {
        "—"
    } else {
        &selected.steam_app_id
    };
    let selection = &view.rails.selection;
    let data = (selection.name() == Some(&name)).then_some(selection);
    let detail = data.and_then(|data| data.details.as_deref());
    let profile = detail.map(|detail| &detail.profile);
    let mut status = section(theme, "Status").child(muted(theme, format!("Steam app {steam}")));
    let mut active = section(theme, "Active profile");
    match profile {
        Some(Ok(profile)) => {
            let network = if profile.network_isolation {
                "Isolated"
            } else {
                "Default"
            };
            status = status.child(muted(theme, format!("Network · {network}")));
            active = active
                .child(muted(theme, name.clone()))
                .child(muted(
                    theme,
                    format!("Prefix · {}", value(&profile.prefix_path)),
                ))
                .child(muted(
                    theme,
                    format!("Proton · {}", value(&profile.proton_path)),
                ));
        }
        Some(Err(error)) => active = active.child(muted(theme, error.message.clone())),
        None => active = active.child(muted(theme, "Loading profile…")),
    }
    if favorite {
        status = status.child(muted(theme, "Favorite"));
    }
    let mut health = section(theme, "Health");
    health = match detail.map(|detail| &detail.health) {
        Some(Ok(report)) => health.child(muted(theme, report.level.label())).children(
            report
                .issues
                .iter()
                .map(|issue| muted(theme, issue.message.clone())),
        ),
        Some(Err(error)) => health.child(muted(theme, error.message.clone())),
        None => health.child(muted(theme, "Loading health…")),
    };
    let mut recent = section(theme, "Recent launches");
    recent = match data.and_then(|data| data.history.as_ref()) {
        Some(Ok(history)) if history.rows.is_empty() => recent.child(muted(
            theme,
            "No recent launches recorded for this profile.",
        )),
        Some(Ok(history)) => recent.children(
            history
                .rows
                .iter()
                .take(20)
                .map(|row| launch_row(theme, row)),
        ),
        Some(Err(error)) => recent.child(muted(theme, error.message.clone())),
        None => recent.child(muted(theme, "Loading recent launches…")),
    };
    let launch_enabled = view.launch.is_some() && !view.vm.is_running(&name);
    let favorite_enabled = view.vm.favorites_available();
    let subtitle = format!("Profile · {name}");
    let launch = screen.clone();
    let launch_name = name.clone();
    let favorite_screen = screen.clone();
    let favorite_label = if favorite {
        "Remove favorite"
    } else {
        "Add favorite"
    };
    let actions = section(theme, "Quick actions")
        .child(
            action_button(
                theme,
                "library.inspector.launch",
                format!("Launch {display_name}"),
                launch_enabled,
            )
            .on_activate(move |_, cx| menu::launch(&launch, &launch_name, cx))
            .build(focus, window, cx),
        )
        .child(
            action_button(theme, "library.inspector.edit", "Edit profile".into(), true)
                .on_activate(card::open(screen, &name, DetailTab::Profiles))
                .build(focus, window, cx),
        )
        .child(
            action_button(
                theme,
                "library.inspector.favorite",
                favorite_label.into(),
                favorite_enabled,
            )
            .on_activate(move |_, cx| {
                favorite_screen.update(cx, |view, cx| {
                    view.send(LibraryIntent::ToggleFavorite(name.clone()), cx);
                });
            })
            .build(focus, window, cx),
        );

    rail.child(
        section(theme, "Overview")
            .child(
                styles::text(theme, TextRole::Heading)
                    .apply(div())
                    .child(display_name),
            )
            .child(muted(theme, subtitle)),
    )
    .child(status)
    .child(actions)
    .child(active)
    .child(recent)
    .child(health)
    .into_any_element()
}

fn value(value: &str) -> &str {
    if value.is_empty() {
        "—"
    } else {
        value
    }
}

pub(super) fn frame(theme: &Theme, id: &'static str, label: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .aria_label(label)
        .size_full()
        .overflow_y_scroll()
        .bg(theme.color(ColorToken::Surface))
        .border_l_1()
        .border_color(theme.color(ColorToken::Border))
        .p(theme.spacing(16.0))
        .flex()
        .flex_col()
        .gap(theme.spacing(16.0))
}

pub(super) fn section(theme: &Theme, label: &'static str) -> Div {
    div()
        .flex_none()
        .flex()
        .flex_col()
        .gap(theme.spacing(6.0))
        .child(
            styles::text(theme, TextRole::Body)
                .apply(div())
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(label),
        )
}

pub(super) fn muted(theme: &Theme, text: impl Into<gpui::SharedString>) -> Div {
    styles::text(theme, TextRole::Muted)
        .apply(div())
        .child(text.into())
}

pub(super) fn action_button(
    theme: &Theme,
    id: impl Into<crosshook_widgets::focus::FocusId>,
    label: String,
    enabled: bool,
) -> Focusable {
    let face = styles::button(theme, ButtonVariant::Secondary, ButtonSize::Compact)
        .apply(div())
        .flex()
        .items_center()
        .child(label.clone());
    Focusable::new(id, Zone::Inspector, A11y::new(Role::Button, label), face).disabled(!enabled)
}

pub(super) fn launch_row(theme: &Theme, row: &LaunchRow) -> Div {
    let status = match row.status.as_str() {
        "started" => "In progress",
        "succeeded" => "Succeeded",
        "failed" => "Failed",
        "abandoned" => "Abandoned",
        other => other,
    };
    let extra = row.finished.as_ref().map_or_else(
        || row.method.clone(),
        |time| format!("{} · finished {time}", row.method),
    );
    div()
        .child(muted(theme, format!("{} · {status}", row.started)))
        .child(muted(theme, extra))
}
