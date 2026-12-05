//! The Install tab's Lutris trigger and page-level prepare/result texts.

use crosshook_view_model::install::LutrisImportIntent;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::parts::observed;
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{self, ButtonVariant, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, AnyElement, App, Entity, InteractiveElement as _, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window,
};

use super::field_rows::action_button;
use super::{InstallScreen, INSTALL_PREFIX};

pub(super) fn action(
    screen: &Entity<InstallScreen>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (label, enabled) = {
        let screen = screen.read(cx);
        (
            screen.lutris_model().button_label(),
            // Stay focusable while busy: disabling the opener here would move
            // focus before the modal can save it. `Open` is a no-op outside
            // Idle, so keyboard/gamepad repeats remain safe.
            screen.host.lutris.is_some(),
        )
    };
    action_button(
        screen,
        format!("{INSTALL_PREFIX}lutris"),
        label.to_owned(),
        ButtonVariant::Secondary,
        enabled,
        None,
        |screen, cx| screen.send_lutris(LutrisImportIntent::Open, cx),
        focus,
        window,
        cx,
    )
}

/// The Lutris prepare error or import outcome, as an Alert or Status line
/// with ids `<prefix>.lutris-error` / `<prefix>.lutris-notice` (drawn by
/// the Install page and the Community page).
pub(crate) fn status(
    screen: &Entity<InstallScreen>,
    prefix: &str,
    theme: &Theme,
    cx: &App,
) -> Option<AnyElement> {
    let (error, notice) = {
        let model = screen.read(cx).lutris_model();
        (
            model.error().map(str::to_owned),
            model.notice().map(str::to_owned),
        )
    };
    if let Some(error) = error {
        let text = one_line(&error, 300);
        return Some(observed(
            div()
                .id(SharedString::from(format!("{prefix}.lutris-error")))
                .role(gpui::Role::Alert)
                .aria_label(text.clone())
                .child(
                    styles::text(theme, TextRole::Body)
                        .apply(div())
                        .text_color(theme.color(ColorToken::Danger))
                        .child(text),
                ),
        ));
    }
    notice.map(|notice| {
        let text = one_line(&notice, 300);
        observed(
            div()
                .id(SharedString::from(format!("{prefix}.lutris-notice")))
                .role(gpui::Role::Status)
                .aria_label(text.clone())
                .child(
                    styles::text(theme, TextRole::Body)
                        .apply(div())
                        .text_color(theme.color(ColorToken::Success))
                        .child(text),
                ),
        )
    })
}
