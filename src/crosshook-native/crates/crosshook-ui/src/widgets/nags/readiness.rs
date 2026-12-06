//! The missing-tool nag (Classic's Host tools page reminders): a required
//! tool that is missing warns, an optional one is a reminder; install
//! guidance, when the catalog has one, adds the command to copy.

use crosshook_view_model::nags::ToolNag;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::icons::Icon;
use crosshook_widgets::theme::styles::TextRole;
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{AnyElement, App, Entity, Window};

use super::{copy, dismiss, display_name, docs, frame, guidance, line, Banner};
use crate::screens::nag_board::NagBoard;

/// The missing-tool banner. Its controls come first, in Tab order: Copy
/// install command when the guidance has one, Open documentation when the
/// tool has a docs link (with or without guidance), then Dismiss.
pub(super) fn banner(
    board: &Entity<NagBoard>,
    tool: &ToolNag,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let id = tool.id();
    let name = display_name(&tool.display_name);
    let title = if tool.is_required {
        format!("{name} is missing (required)")
    } else {
        format!("{name} is missing")
    };
    let mut actions = Vec::new();
    if let Some(command) = tool
        .guidance
        .as_ref()
        .and_then(|guidance| guidance.install_command.as_deref())
    {
        actions.push(copy(board, &id, command, theme, focus, window, cx));
    }
    if let Some(url) = tool.docs_url.as_deref() {
        actions.extend(docs(
            board,
            &id,
            url,
            format!("Open {name} documentation"),
            theme,
            focus,
            window,
            cx,
        ));
    }
    actions.push(dismiss(
        board,
        &id,
        format!("Dismiss {name} reminder"),
        theme,
        focus,
        window,
        cx,
    ));
    let icon = if tool.is_required {
        (Icon::TriangleAlert, ColorToken::Warning)
    } else {
        (Icon::Info, ColorToken::AccentStrong)
    };
    // Without guidance the heading says it all: a plain reminder, with the
    // docs link the Open documentation button opens.
    let body = match &tool.guidance {
        Some(install) => guidance(theme, install),
        None => tool
            .docs_url
            .as_deref()
            .map(|url| vec![line(theme, TextRole::Muted, url)])
            .unwrap_or_default(),
    };
    frame(
        theme,
        Banner {
            id,
            title,
            icon,
            body,
            actions,
        },
        cx,
    )
}
