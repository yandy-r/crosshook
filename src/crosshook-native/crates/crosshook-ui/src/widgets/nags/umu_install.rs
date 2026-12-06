//! The umu install nag: how to install umu-launcher on the host, with the
//! command to copy (Classic's onboarding wizard and review summary).

use crosshook_view_model::nags::{InstallGuidance, NagId};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::icons::Icon;
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{AnyElement, App, Entity, Window};

use super::{copy, dismiss, docs, frame, guidance, Banner};
use crate::screens::nag_board::NagBoard;

/// The nag's heading.
const TITLE: &str = "Install umu-launcher on the host";
/// The accessible name of its Open documentation button.
const DOCS_NAME: &str = "Open umu-launcher documentation";
/// The accessible name of its Dismiss button.
const DISMISS_LABEL: &str = "Dismiss umu install tip";

/// The umu install banner. Its controls come first, in Tab order: Copy
/// install command when the catalog has one, Open documentation when it
/// has a link, then Dismiss.
pub(super) fn banner(
    board: &Entity<NagBoard>,
    install: &InstallGuidance,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let id = NagId::UmuInstall;
    let mut actions = Vec::new();
    if let Some(command) = install.install_command.as_deref() {
        actions.push(copy(board, &id, command, theme, focus, window, cx));
    }
    if let Some(url) = install.docs_url.as_deref() {
        actions.extend(docs(
            board,
            &id,
            url,
            DOCS_NAME.to_owned(),
            theme,
            focus,
            window,
            cx,
        ));
    }
    actions.push(dismiss(
        board,
        &id,
        DISMISS_LABEL.to_owned(),
        theme,
        focus,
        window,
        cx,
    ));
    frame(
        theme,
        Banner {
            id,
            title: TITLE.to_owned(),
            icon: (Icon::Info, ColorToken::AccentStrong),
            body: guidance(theme, install),
            actions,
        },
        cx,
    )
}
