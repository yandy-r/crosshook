//! The host tools list of the review stage (Classic `HostToolsReadinessSection` in
//! `ReadinessChecklist.tsx`): tools grouped by category with an OK / Missing / Optional badge,
//! and an Install help toggle (one open at a time) that shows the distro's install command with
//! Copy command, the alternatives and Open docs.
//!
//! The text comes from the readiness catalog, which a user file can replace, so every piece is
//! flattened and bounded before it is drawn. Copy command is offered only when the command
//! survives that unchanged, so what is copied is exactly what is shown. Docs links go through
//! `platform::links::open_link`, which refuses anything off the allow-list with a fixed toast.

use std::rc::Rc;

use crosshook_view_model::onboarding::{
    group_tools, has_install_help, tool_badge, HostToolRow, ReadinessSnapshot, ToolGroup,
};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::overlay::{ModalCx, Overlays, ToastSpec};
use crosshook_widgets::text::{one_line, visible};
use crosshook_widgets::theme::styles::{self, ButtonVariant, TextRole};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Styled as _, Window,
};

use super::review::{tone_color, Env};
use crate::platform::clipboard::Clipboard;
use crate::platform::links::{open_link, ExternalLinks};
use crate::screens::profiles::dialogs;

/// Longest tool name, category or distro label drawn.
const MAX_LABEL: usize = 80;
/// Longest install command drawn. A command that does not fit (or is changed by the text
/// sanitizer) is shown cut and cannot be copied.
pub(super) const MAX_COMMAND: usize = 400;
/// Longest alternatives or description line drawn.
const MAX_LINE: usize = 400;

/// Shown on the toast after Copy command.
pub const COPIED_TOAST: &str = "Command copied";

/// The focus suffix of `tool`'s Install help toggle.
pub fn help_suffix(tool: &str) -> String {
    format!("tool.{tool}.help")
}

/// The focus suffix of `tool`'s Copy command button.
pub fn copy_suffix(tool: &str) -> String {
    format!("tool.{tool}.copy")
}

/// The focus suffix of `tool`'s Open docs button.
pub fn docs_suffix(tool: &str) -> String {
    format!("tool.{tool}.docs")
}

/// What Copy command copies for `command`: the command itself, only when the sanitizer leaves
/// it unchanged (no control, bidi or zero-width character, no cut) and it is not blank.
#[must_use]
pub fn copyable(command: &str) -> Option<&str> {
    (!command.trim().is_empty() && visible(command, MAX_COMMAND) == command).then_some(command)
}

/// The Host Tools section; `None` when the snapshot lists no tools (Classic renders nothing).
pub(super) fn tools_section(
    snapshot: &ReadinessSnapshot,
    expanded: Option<&str>,
    env: &Env,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    if snapshot.tools.is_empty() {
        return None;
    }
    let theme = Theme::global(cx).clone();
    let mut section = div().flex().flex_col().gap(theme.spacing(8.0)).child(
        styles::text(&theme, TextRole::Heading)
            .apply(div())
            .child("Host Tools"),
    );
    let distro = one_line(&snapshot.detected_distro_family, MAX_LABEL);
    if !distro.is_empty() {
        section = section.child(
            styles::text(&theme, TextRole::Muted)
                .apply(div())
                .child(format!("Detected host: {distro}")),
        );
    }
    for group in group_tools(&snapshot.tools) {
        section = section.child(group_block(
            &group, expanded, env, &theme, mcx, focus, window, cx,
        ));
    }
    Some(section.into_any_element())
}

#[allow(clippy::too_many_arguments)] // The modal's drawing context travels together.
fn group_block(
    group: &ToolGroup<'_>,
    expanded: Option<&str>,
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
            .child(one_line(&group.label, MAX_LABEL)),
    );
    for tool in &group.tools {
        block = block.child(tool_row(tool, expanded, env, theme, mcx, focus, window, cx));
    }
    block.into_any_element()
}

#[allow(clippy::too_many_arguments)] // The modal's drawing context travels together.
fn tool_row(
    tool: &HostToolRow,
    expanded: Option<&str>,
    env: &Env,
    theme: &Theme,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let badge = tool_badge(tool);
    let open = expanded == Some(tool.tool_id.as_str());
    let name = one_line(&tool.display_name, MAX_LABEL);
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
                        .child(format!("{name} ({})", badge.label())),
                ),
        );
    if has_install_help(tool) {
        let toggle = env.toggle_help.clone();
        let id = tool.tool_id.clone();
        head = head.child(dialogs::button(
            mcx,
            focus,
            &help_suffix(&tool.tool_id),
            if open { "Hide" } else { "Install help" },
            ButtonVariant::Ghost,
            true,
            move |window, cx| toggle(id.clone(), window, cx),
            window,
            cx,
        ));
    }
    let mut row = div()
        .debug_selector(|| format!("onboarding.tool.{}", tool.tool_id))
        .flex()
        .flex_col()
        .gap(theme.spacing(6.0))
        .child(head);
    if open {
        row = row.child(help_panel(tool, env, theme, mcx, focus, window, cx));
    }
    row.into_any_element()
}

fn help_panel(
    tool: &HostToolRow,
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
    let mut buttons = Vec::new();
    if let Some(command) = tool.install_command.as_deref() {
        let family = tool
            .install_distro_family
            .as_deref()
            .map(|family| one_line(family, MAX_LABEL))
            .filter(|family| !family.is_empty());
        let line = visible(command, MAX_COMMAND);
        panel = panel.child(
            styles::text(theme, TextRole::Mono)
                .apply(div().overflow_hidden())
                .child(match family {
                    Some(family) => format!("{family}: {line}"),
                    None => line,
                }),
        );
        if let Some(text) = copyable(command) {
            buttons.push(copy_button(
                &tool.tool_id,
                text,
                env,
                mcx,
                focus,
                window,
                cx,
            ));
        }
    }
    if let Some(alternatives) = tool
        .alternatives
        .as_deref()
        .map(|text| one_line(text, MAX_LINE))
        .filter(|text| !text.is_empty())
    {
        panel = panel.child(dialogs::paragraph(theme, alternatives));
    }
    if let Some(url) = tool
        .docs_url
        .as_deref()
        .filter(|url| !url.trim().is_empty())
    {
        buttons.push(docs_button(
            &docs_suffix(&tool.tool_id),
            url,
            env,
            mcx,
            focus,
            window,
            cx,
        ));
    }
    panel
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(theme.spacing(8.0))
                .children(buttons),
        )
        .into_any_element()
}

fn copy_button(
    tool: &str,
    text: &str,
    env: &Env,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let text = text.to_owned();
    let (clipboard, overlays) = (env.clipboard.clone(), env.overlays.clone());
    dialogs::button(
        mcx,
        focus,
        &copy_suffix(tool),
        "Copy command",
        ButtonVariant::Secondary,
        true,
        move |_, cx| copy(&*clipboard, &overlays, &text, cx),
        window,
        cx,
    )
}

/// Writes `text` to the clipboard and confirms with a toast. The text is never logged.
fn copy(clipboard: &dyn Clipboard, overlays: &Overlays, text: &str, cx: &mut App) {
    clipboard.write_text(text, cx);
    overlays.toast(ToastSpec::success(COPIED_TOAST), cx);
}

/// An Open docs button for `url`: the link goes through the allow-list check, never raw to the desktop.
pub(super) fn docs_button(
    suffix: &str,
    url: &str,
    env: &Env,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let url = url.to_owned();
    let (links, overlays): (Rc<dyn ExternalLinks>, Overlays) =
        (env.links.clone(), env.overlays.clone());
    dialogs::button(
        mcx,
        focus,
        suffix,
        "Open docs",
        ButtonVariant::Secondary,
        true,
        move |_, cx| open_link(links.clone(), &overlays, url.clone(), cx).detach(),
        window,
        cx,
    )
}
