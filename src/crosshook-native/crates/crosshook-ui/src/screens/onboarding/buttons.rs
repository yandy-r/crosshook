//! The command line with its Copy command and Open docs buttons, which the review stage's tools
//! and guidance share ([`command_line`], [`action_row`]).
//!
//! Each button's accessible name says what it acts on (`Copy command for Gamescope`) while its
//! visible label stays short, since a list of tools holds many of them. Copy writes exactly the
//! text the display model approved ([`super::display::copyable`]) and never logs it. Docs links
//! go through `platform::links::open_link`, which refuses anything off the allow-list with a
//! fixed toast.

use std::rc::Rc;

use crosshook_widgets::focus::{A11y, FocusLayer, Role};
use crosshook_widgets::overlay::{ModalCx, Overlays, ToastSpec};
use crosshook_widgets::theme::styles::{self, ButtonVariant, TextRole};
use crosshook_widgets::theme::Theme;
use gpui::{div, AnyElement, App, IntoElement as _, ParentElement as _, Styled as _, Window};

use super::display::Command;
use super::review::Env;
use crate::platform::clipboard::Clipboard;
use crate::platform::links::{open_link, ExternalLinks};
use crate::screens::profiles::dialogs;

/// Shown on the toast after Copy command.
pub const COPIED_TOAST: &str = "Command copied";

/// A Copy command button (`suffix`) that writes `text`; `name` is the accessible name.
#[allow(clippy::too_many_arguments)] // The modal's drawing context travels together.
fn copy_button(
    suffix: &str,
    name: String,
    text: &str,
    env: &Env,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let text = text.to_owned();
    let (clipboard, overlays) = (env.clipboard.clone(), env.overlays.clone());
    dialogs::button_described(
        mcx,
        focus,
        suffix,
        "Copy command",
        A11y::new(Role::Button, name),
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

/// An Open docs button (`suffix`) for `url`; `name` is the accessible name. The link goes
/// through the allow-list check, never raw to the desktop.
#[allow(clippy::too_many_arguments)] // The modal's drawing context travels together.
fn docs_button(
    suffix: &str,
    name: String,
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
    dialogs::button_described(
        mcx,
        focus,
        suffix,
        "Open docs",
        A11y::new(Role::Button, name),
        ButtonVariant::Secondary,
        true,
        move |_, cx| open_link(links.clone(), &overlays, url.clone(), cx).detach(),
        window,
        cx,
    )
}

/// What one button acts on, with its focus suffix and accessible name.
pub(super) struct Target<'a> {
    pub suffix: String,
    pub name: String,
    /// The text Copy command writes, or the link Open docs opens.
    pub value: &'a str,
}

impl<'a> Target<'a> {
    pub(super) fn new(suffix: impl Into<String>, name: impl Into<String>, value: &'a str) -> Self {
        Self {
            suffix: suffix.into(),
            name: name.into(),
            value,
        }
    }
}

/// The install command as drawn: monospaced, clipped to its box.
pub(super) fn command_line(theme: &Theme, command: &Command) -> AnyElement {
    styles::text(theme, TextRole::Mono)
        .apply(div().overflow_hidden())
        .child(command.line.clone())
        .into_any_element()
}

/// The row of buttons under a command, wrapped: Copy command for `copy` and Open docs for
/// `docs`, each only when given. Empty when neither is.
#[allow(clippy::too_many_arguments)] // The modal's drawing context travels together.
pub(super) fn action_row(
    copy: Option<Target<'_>>,
    docs: Option<Target<'_>>,
    theme: &Theme,
    env: &Env,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let mut buttons = Vec::new();
    if let Some(Target {
        suffix,
        name,
        value,
    }) = copy
    {
        buttons.push(copy_button(
            &suffix, name, value, env, mcx, focus, window, cx,
        ));
    }
    if let Some(Target {
        suffix,
        name,
        value,
    }) = docs
    {
        buttons.push(docs_button(
            &suffix, name, value, env, mcx, focus, window, cx,
        ));
    }
    div()
        .flex()
        .flex_row()
        .flex_wrap()
        .gap(theme.spacing(8.0))
        .children(buttons)
        .into_any_element()
}
