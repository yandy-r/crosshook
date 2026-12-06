//! The host tools list of the review stage (Classic `HostToolsReadinessSection` in
//! `ReadinessChecklist.tsx`): tools grouped by category with an OK / Missing / Optional badge,
//! and an Install help toggle (one open at a time) that shows the distro's install command with
//! Copy command, the alternatives and Open docs.
//!
//! Draws the display model ([`super::display`]), whose text is already flattened and bounded.
//! A tool's controls are named by its row index (`tool.<index>.help`), so two tools that share
//! an id never share a focus id, and by the tool's name for a screen reader (`Copy command for
//! Gamescope`). A missing tool also offers Dismiss reminder (`tool.<index>.dismiss`) through
//! the shared nag board (YAN-2863); a dismissed tool keeps its row but drops its install help,
//! as Classic does when the service strips a dismissed tool's guidance.

use crosshook_view_model::nags::NagId;
use crosshook_view_model::onboarding::ToolBadge;
use crosshook_widgets::focus::{A11y, FocusLayer, Role};
use crosshook_widgets::overlay::ModalCx;
use crosshook_widgets::theme::styles::{self, ButtonVariant, TextRole};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Styled as _, Window,
};

use super::buttons::{action_row, command_line, Target};
use super::display::{Group, Help, ReadinessDisplay, ToolLine};
use super::guidance::DISMISS_REMINDER;
use super::nags::Dismissals;
use super::review::{more_line, tone_color, Env};
use crate::screens::profiles::dialogs;

/// The focus suffix of the tool drawn at `index`: its Install help toggle.
fn help_suffix(index: usize) -> String {
    format!("tool.{index}.help")
}

/// The focus suffix of the tool's Dismiss reminder button.
fn dismiss_suffix(index: usize) -> String {
    format!("tool.{index}.dismiss")
}

/// The focus suffix of the tool's Copy command button.
fn copy_suffix(index: usize) -> String {
    format!("tool.{index}.copy")
}

/// The focus suffix of the tool's Open docs button.
fn docs_suffix(index: usize) -> String {
    format!("tool.{index}.docs")
}

/// The Host Tools section; `None` when the snapshot lists no tools (Classic renders nothing).
#[allow(clippy::too_many_arguments)] // The modal's drawing context travels together.
pub(super) fn tools_section(
    display: &ReadinessDisplay,
    expanded: Option<&(usize, String)>,
    dismissals: &Dismissals,
    env: &Env,
    theme: &Theme,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    if display.groups.is_empty() {
        return None;
    }
    let mut section = div().flex().flex_col().gap(theme.spacing(8.0)).child(
        styles::text(theme, TextRole::Heading)
            .apply(div())
            .child("Host Tools"),
    );
    if !display.distro.is_empty() {
        section = section.child(
            styles::text(theme, TextRole::Muted)
                .apply(div())
                .child(format!("Detected host: {}", display.distro)),
        );
    }
    for group in &display.groups {
        section = section.child(group_block(
            group, expanded, dismissals, env, theme, mcx, focus, window, cx,
        ));
    }
    if display.tools_hidden > 0 {
        section = section.child(more_line(
            theme,
            display.tools_hidden,
            "onboarding.tools-more",
        ));
    }
    Some(section.into_any_element())
}

#[allow(clippy::too_many_arguments)] // The modal's drawing context travels together.
fn group_block(
    group: &Group,
    expanded: Option<&(usize, String)>,
    dismissals: &Dismissals,
    env: &Env,
    theme: &Theme,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let mut block = div().flex().flex_col().gap(theme.spacing(6.0)).child(
        styles::text(theme, TextRole::Caption)
            .apply(div())
            .child(group.label.clone()),
    );
    for tool in &group.tools {
        let open = expanded.is_some_and(|(index, id)| *index == tool.index && *id == tool.id);
        block = block.child(tool_row(
            tool, open, dismissals, env, theme, mcx, focus, window, cx,
        ));
    }
    block.into_any_element()
}

#[allow(clippy::too_many_arguments)] // The modal's drawing context travels together.
fn tool_row(
    tool: &ToolLine,
    open: bool,
    dismissals: &Dismissals,
    env: &Env,
    theme: &Theme,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let badge = tool.badge;
    let mut head = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(theme.spacing(8.0))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(theme.spacing(8.0))
                .child(
                    div()
                        .text_color(tone_color(theme, badge.tone()))
                        .child(badge.glyph()),
                )
                .child(
                    styles::text(theme, TextRole::Body)
                        .apply(div())
                        .child(format!("{} ({})", tool.name, badge.label())),
                ),
        );
    // A dismissed missing tool keeps its row but drops its install help (Classic strips the
    // guidance), so it offers neither Install help nor Dismiss reminder again.
    let dismissed = dismissals.tool(&tool.id);
    let help = tool.help.as_ref().filter(|_| !dismissed);
    let open = open && help.is_some();
    if help.is_some() {
        let toggle = env.toggle_help.clone();
        let id = tool.id.clone();
        let index = tool.index;
        let name = if open {
            format!("Hide install help for {}", tool.name)
        } else {
            format!("Install help for {}", tool.name)
        };
        head = head.child(dialogs::button_described(
            mcx,
            focus,
            &help_suffix(tool.index),
            if open { "Hide" } else { "Install help" },
            A11y::new(Role::Button, name)
                .expanded(open)
                .names_its_state(),
            ButtonVariant::Ghost,
            true,
            move |window, cx| toggle(index, id.clone(), window, cx),
            window,
            cx,
        ));
    }
    if dismissals.dismissible && !dismissed && badge != ToolBadge::Ok {
        let dismiss = env.dismiss.clone();
        let id = NagId::Tool(tool.id.clone());
        head = head.child(dialogs::button_described(
            mcx,
            focus,
            &dismiss_suffix(tool.index),
            DISMISS_REMINDER,
            A11y::new(Role::Button, format!("Dismiss {} reminder", tool.name)),
            ButtonVariant::Ghost,
            true,
            move |window, cx| dismiss(id.clone(), window, cx),
            window,
            cx,
        ));
    }
    let mut row = div()
        .debug_selector(|| format!("onboarding.tool.{}", tool.index))
        .flex()
        .flex_col()
        .gap(theme.spacing(6.0))
        .child(head);
    if let Some(help) = help.filter(|_| open) {
        row = row.child(help_panel(tool, help, env, theme, mcx, focus, window, cx));
    }
    row.into_any_element()
}

#[allow(clippy::too_many_arguments)] // The modal's drawing context travels together.
fn help_panel(
    tool: &ToolLine,
    help: &Help,
    env: &Env,
    theme: &Theme,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let mut panel = div()
        .flex()
        .flex_col()
        .gap(theme.spacing(6.0))
        .pl(theme.spacing(24.0));
    if let Some(command) = &help.install.command {
        panel = panel.child(command_line(theme, command));
    }
    if let Some(alternatives) = &help.alternatives {
        panel = panel.child(dialogs::paragraph(theme, alternatives.clone()));
    }
    let copy = help
        .install
        .command
        .as_ref()
        .and_then(|command| command.copy.as_deref());
    panel
        .child(action_row(
            copy.map(|text| {
                Target::new(
                    copy_suffix(tool.index),
                    format!("Copy command for {}", tool.name),
                    text,
                )
            }),
            help.install.docs.as_deref().map(|url| {
                Target::new(
                    docs_suffix(tool.index),
                    format!("Open docs for {}", tool.name),
                    url,
                )
            }),
            theme,
            env,
            mcx,
            focus,
            window,
            cx,
        ))
        .into_any_element()
}
