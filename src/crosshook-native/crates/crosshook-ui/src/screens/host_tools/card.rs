//! One tool card (Classic `HostToolCard`): header with status, chips and
//! the detected version and path; Guidance and Details expand inline.
//!
//! Controls are named `host-tools.tool.<index>.<control>`, where `index` is
//! the tool's position in the snapshot (stable while filtering). Catalog
//! text can come from a user override file and probe output from the host,
//! so every line is flattened by the widgets sanitizer; a command or path is
//! copied only when the shown text is exactly what is copied.

use crosshook_view_model::host_tools::select::install_command_label;
use crosshook_view_model::host_tools::{
    category_label, tool_tooltip, CardStatus, Intent, ToolDetails,
};
use crosshook_view_model::onboarding::{has_install_help, HostToolRow};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::icons::Icon;
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{
    self, ButtonVariant, IconSize, SurfaceKind, TextRole, Tone,
};
use crosshook_widgets::theme::{ColorToken, LengthToken, Theme};
use gpui::{
    div, AnyElement, App, Entity, IntoElement as _, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window,
};

use super::{HostToolsScreen, COMMAND_COPIED, PATH_COPIED};
use crate::screens::discover::controls::{button, pill};

/// Longest name, label or prose line.
const MAX_LINE: usize = 240;
/// Longest command shown.
const MAX_COMMAND: usize = 2000;

/// What one card shows, read once per frame.
struct Card {
    open_guidance: bool,
    open_details: bool,
    probing: bool,
    details: Option<ToolDetails>,
}

fn label(theme: &Theme, text: String) -> AnyElement {
    styles::text(theme, TextRole::Caption)
        .apply(div())
        .child(text)
        .into_any_element()
}

fn mono(theme: &Theme, text: String) -> AnyElement {
    styles::text(theme, TextRole::Mono)
        .apply(div())
        .child(text)
        .into_any_element()
}

/// The card of `tool`, the `index`-th row of the snapshot.
pub(super) fn build(
    screen: &Entity<HostToolsScreen>,
    theme: &Theme,
    index: usize,
    tool: &HostToolRow,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let state = {
        let model = &screen.read(cx).model;
        Card {
            open_guidance: model.guidance_open(&tool.tool_id),
            open_details: model.details_open(&tool.tool_id),
            probing: model.probing_details(&tool.tool_id),
            details: model.details(&tool.tool_id).cloned(),
        }
    };
    let id = |control: &str| format!("host-tools.tool.{index}.{control}");
    let name = one_line(&tool.display_name, MAX_LINE);
    let status = CardStatus::of(tool);

    let mut header = div()
        .flex()
        .flex_col()
        .gap(theme.spacing(6.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(theme.spacing(8.0))
                .child(status_mark(theme, status))
                .child(
                    styles::text(theme, TextRole::Heading)
                        .apply(div())
                        .child(name.clone()),
                ),
        )
        .child(
            styles::text(theme, TextRole::Muted)
                .apply(div())
                .child(tool_tooltip(&tool.tool_id)),
        )
        .child(label(
            theme,
            format!("Tool ID: {}", one_line(&tool.tool_id, MAX_LINE)),
        ))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(theme.spacing(6.0))
                .child(pill(
                    theme,
                    Tone::Neutral,
                    one_line(&category_label(&tool.category), MAX_LINE),
                ))
                .child(pill(
                    theme,
                    Tone::Neutral,
                    if tool.is_required {
                        "Required"
                    } else {
                        "Optional"
                    },
                ))
                .child(pill(theme, status_tone(status), status.label())),
        );
    if let Some(details) = state.details.as_ref().filter(|details| !details.is_empty()) {
        if let Some(version) = &details.version {
            header = header
                .child(label(theme, "Version".to_owned()))
                .child(mono(theme, version.clone()));
        }
        if let Some(path) = &details.path {
            header = header
                .child(label(theme, "Resolved path".to_owned()))
                .child(mono(theme, path.clone()));
        }
    }

    let target = screen.clone();
    let tool_id = tool.tool_id.clone();
    let guidance = button(
        theme,
        id("guidance"),
        if state.open_guidance {
            "Hide guidance"
        } else {
            "Guidance"
        },
        ButtonVariant::Secondary,
        !has_install_help(tool),
    )
    .aria(move |el| el.aria_expanded(state.open_guidance))
    .on_activate(move |_, cx| {
        target.update(cx, |s, cx| {
            s.send(Intent::ToggleGuidance(tool_id.clone()), cx);
        });
    })
    .build(focus, window, cx);
    let target = screen.clone();
    let tool_id = tool.tool_id.clone();
    let details_label = if state.open_details {
        "Hide details"
    } else if state.probing {
        "Loading details\u{2026}"
    } else {
        "Details"
    };
    let details = button(
        theme,
        id("details"),
        details_label,
        ButtonVariant::Ghost,
        state.probing,
    )
    .aria(move |el| el.aria_expanded(state.open_details))
    .on_activate(move |_, cx| {
        target.update(cx, |s, cx| {
            s.send(Intent::ToggleDetails(tool_id.clone()), cx);
        });
    })
    .build(focus, window, cx);

    let mut card = styles::surface(theme, SurfaceKind::Panel)
        .apply(div())
        .flex_1()
        .min_w(theme.scaled(280.0))
        .max_w(theme.scaled(520.0))
        .flex()
        .flex_col()
        .gap(theme.spacing(10.0))
        .p(theme.spacing(12.0))
        .rounded(theme.length(LengthToken::RadiusMd))
        .child(header)
        .child(
            div()
                .flex()
                .gap(theme.spacing(8.0))
                .child(guidance)
                .child(details),
        );
    if state.open_guidance {
        card = card.child(guidance_section(
            screen, theme, tool, &id, focus, window, cx,
        ));
    }
    if state.open_details {
        card = card.child(details_section(
            screen,
            theme,
            state.details.as_ref(),
            &id,
            focus,
            window,
            cx,
        ));
    }
    card.into_any_element()
}

fn status_tone(status: CardStatus) -> Tone {
    match status {
        CardStatus::Available => Tone::Success,
        CardStatus::Missing => Tone::Danger,
        CardStatus::OptionalMissing => Tone::Warning,
    }
}

fn guidance_section(
    screen: &Entity<HostToolsScreen>,
    theme: &Theme,
    tool: &HostToolRow,
    id: &dyn Fn(&str) -> String,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let mut section = div().flex().flex_col().gap(theme.spacing(6.0));
    let mut actions = Vec::new();
    // A dismissed reminder drops the install command, as Classic's refresh
    // after a dismissal does; the card and its docs stay.
    let dismissed = HostToolsScreen::dismissed(screen, &tool.tool_id, cx);
    if let Some(command) = tool.install_command.as_deref().filter(|_| !dismissed) {
        let shown = one_line(command, MAX_COMMAND);
        section = section
            .child(label(
                theme,
                install_command_label(
                    tool.install_distro_family
                        .as_deref()
                        .map(|f| one_line(f, MAX_LINE))
                        .as_deref(),
                ),
            ))
            .child(mono(theme, shown.clone()));
        if shown == command {
            let target = screen.clone();
            let command = command.to_owned();
            actions.push(
                button(
                    theme,
                    id("copy"),
                    "Copy command",
                    ButtonVariant::Secondary,
                    false,
                )
                .on_activate(move |_, cx| {
                    HostToolsScreen::copy(&target, &command, COMMAND_COPIED, cx);
                })
                .build(focus, window, cx),
            );
        }
    }
    if let Some(alternatives) = tool.alternatives.as_deref() {
        section = section.child(
            styles::text(theme, TextRole::Muted)
                .apply(div())
                .child(one_line(alternatives, MAX_LINE)),
        );
    }
    if let Some(url) = tool.docs_url.clone() {
        let target = screen.clone();
        actions.push(
            button(
                theme,
                id("docs"),
                "Open docs",
                ButtonVariant::Secondary,
                false,
            )
            .on_activate(move |_, cx| HostToolsScreen::open_docs(&target, &url, cx))
            .build(focus, window, cx),
        );
    }
    if !tool.is_available {
        let target = screen.clone();
        let tool_id = tool.tool_id.clone();
        actions.push(
            button(
                theme,
                id("dismiss"),
                "Dismiss reminder",
                ButtonVariant::Ghost,
                false,
            )
            .on_activate(move |_, cx| HostToolsScreen::dismiss(&target, &tool_id, cx))
            .build(focus, window, cx),
        );
    }
    section
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(theme.spacing(8.0))
                .children(actions),
        )
        .into_any_element()
}

fn details_section(
    screen: &Entity<HostToolsScreen>,
    theme: &Theme,
    details: Option<&ToolDetails>,
    id: &dyn Fn(&str) -> String,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let section = div().flex().flex_col().gap(theme.spacing(6.0));
    let Some(details) = details.filter(|details| !details.is_empty()) else {
        return section
            .child(
                styles::text(theme, TextRole::Muted)
                    .apply(div())
                    .child("No version or path details have been captured yet."),
            )
            .into_any_element();
    };
    let mut section = section;
    if let Some(version) = &details.version {
        section = section
            .child(label(theme, "Detected version".to_owned()))
            .child(mono(theme, version.clone()));
    }
    if let Some(path) = &details.path {
        section = section
            .child(label(theme, "Detected path".to_owned()))
            .child(mono(theme, path.clone()));
    }
    if let Some(path) = details.copy_path.clone() {
        let target = screen.clone();
        section = section.child(
            div().flex().child(
                button(
                    theme,
                    id("copy-path"),
                    "Copy path",
                    ButtonVariant::Secondary,
                    false,
                )
                .on_activate(move |_, cx| HostToolsScreen::copy(&target, &path, PATH_COPIED, cx))
                .build(focus, window, cx),
            ),
        );
    }
    section.into_any_element()
}

/// The header mark of a card status, drawn from the embedded icon set: the
/// embedded fonts lack Classic's check and cross marks, which would fall back
/// to a system font (YAN-2794, YAN-3038).
fn status_mark(theme: &Theme, status: CardStatus) -> AnyElement {
    let (icon, color) = match status {
        CardStatus::Available => (Icon::Check, ColorToken::Success),
        CardStatus::Missing => (Icon::X, ColorToken::Danger),
        CardStatus::OptionalMissing => (Icon::TriangleAlert, ColorToken::Warning),
    };
    styles::icon(theme, icon, IconSize::Sm, color).into_any_element()
}
