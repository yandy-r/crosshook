//! The Proton tab's Installed versions: every installed tool (Classic's `useProtonInstalls`
//! order) with its location. Directory names come from disk and are flattened with `one_line`.

use crosshook_view_model::proton_manager::InstalledTool;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::parts::{observed, status_line};
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{self, TextRole, Tone};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, Entity, InteractiveElement as _,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window,
};

use super::view::NAME_MAX;
use super::ProtonVersionsPanel;
use crate::screens::proton_manager::controls::muted;

/// Every installed tool, official first, with its location.
pub(super) fn installed_body(
    screen: &Entity<ProtonVersionsPanel>,
    theme: &Theme,
    _: &mut FocusLayer,
    _: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let tools: Vec<InstalledTool> = screen
        .read(cx)
        .vm
        .installed()
        .into_iter()
        .cloned()
        .collect();
    if tools.is_empty() {
        return status_line(
            theme,
            "compatibility.proton.installed-empty",
            "No Proton versions are installed.",
            cx,
        );
    }
    let count = tools.len();
    let rows = tools.iter().enumerate().map(|(index, tool)| {
        let name = one_line(&tool.name, NAME_MAX);
        let location = one_line(&tool.display, 240);
        let label = if tool.is_official {
            format!("{name}, Official, {location}")
        } else {
            format!("{name}, {location}")
        };
        let selector = format!("installed:{name}");
        observed(
            div()
                .id(("compatibility.proton.installed", index))
                .role(gpui::Role::ListItem)
                .aria_label(label)
                .aria_position_in_set(index + 1)
                .aria_size_of_set(count)
                .debug_selector(move || selector.clone())
                .flex()
                .flex_wrap()
                .items_center()
                .gap(theme.spacing(8.0))
                .py(theme.spacing(4.0))
                .child(
                    styles::text(theme, TextRole::Body)
                        .apply(div())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(name),
                )
                .when(tool.is_official, |row| {
                    row.child(
                        styles::tone(theme, Tone::Info)
                            .apply(div())
                            .px(theme.spacing(8.0))
                            .rounded_full()
                            .text_size(theme.scaled(11.0))
                            .child("Official"),
                    )
                })
                .child(muted(theme, location)),
        )
    });
    observed(
        div()
            .id("compatibility.proton.installed")
            .role(gpui::Role::List)
            .aria_label("Installed Proton versions")
            .flex()
            .flex_col()
            .children(rows),
    )
}
