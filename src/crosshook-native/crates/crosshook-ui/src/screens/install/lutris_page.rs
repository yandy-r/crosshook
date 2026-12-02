//! The Install tab's Lutris trigger and page-level prepare/result texts.

use crosshook_view_model::install::LutrisImportIntent;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{self, ButtonVariant, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, AnyElement, App, Entity, InteractiveElement as _, IntoElement as _, ParentElement as _,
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

pub(super) fn status(
    screen: &Entity<InstallScreen>,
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
        return Some(
            div()
                .id("install.game.lutris-error")
                .role(gpui::Role::Alert)
                .child(
                    styles::text(theme, TextRole::Body)
                        .apply(div())
                        .text_color(theme.color(ColorToken::Danger))
                        .child(one_line(&error, 300)),
                )
                .into_any_element(),
        );
    }
    notice.map(|notice| {
        div()
            .id("install.game.lutris-notice")
            .role(gpui::Role::Status)
            .child(
                styles::text(theme, TextRole::Body)
                    .apply(div())
                    .text_color(theme.color(ColorToken::Success))
                    .child(one_line(&notice, 300)),
            )
            .into_any_element()
    })
}
