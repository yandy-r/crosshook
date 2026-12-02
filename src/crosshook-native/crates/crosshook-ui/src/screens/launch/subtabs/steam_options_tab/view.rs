//! The Steam Options sub-tab's body (see `super`): heading, intro, the
//! capability advisories, the failure banner, the preview line and Copy.
//!
//! Parity oracle: React `SteamOptionsTabContent.tsx` and
//! `SteamLaunchOptionsPanel.tsx`.

use crosshook_view_model::launch::options::steam_options::{INTRO, TITLE};
use crosshook_widgets::focus::{FocusId, FocusLayer};
use crosshook_widgets::theme::styles::{self, ButtonVariant, TextRole, Tone};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, Entity, InteractiveElement as _, IntoElement as _, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window,
};

use super::SteamOptionsTab;
use crate::screens::launch::subtabs::section::{banner, button, observed, text_line, Section};

/// Focus id prefix of the tab's controls.
pub const PREFIX: &str = "launch.options.steam";

/// The Steam Options section, with `chip` in the header's actions slot.
pub(crate) fn build(
    tab: &Entity<SteamOptionsTab>,
    chip: Option<AnyElement>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (preview, advisories, error, can_copy, copy_label) = {
        let state = tab.read(cx).state();
        (
            state.preview_text().to_owned(),
            state.advisories().join(" "),
            state.error().map(str::to_owned),
            state.copyable().is_some(),
            state.copy_label().text(),
        )
    };
    let mut section = Section::new(
        "launch.options.steam.section",
        "Steam Options",
        "Steam Launch Options",
    )
    .actions(chip)
    .body(text_line(theme, TextRole::Heading, TITLE))
    .body(text_line(theme, TextRole::Muted, INTRO));
    if !advisories.is_empty() {
        section = section.body(banner(
            theme,
            "launch.options.steam.advisories",
            &advisories,
            Tone::Warning,
        ));
    }
    if let Some(error) = &error {
        section = section.body(banner(
            theme,
            "launch.options.steam.error",
            &crosshook_widgets::text::one_line(error, 240),
            Tone::Danger,
        ));
    }
    let line = {
        let selector = format!("steam:{preview}");
        let line = styles::text(theme, TextRole::Mono)
            .apply(div())
            .id("launch.options.steam.preview")
            .role(gpui::Role::Code)
            .aria_label(preview.clone())
            .debug_selector(move || selector.clone())
            .flex_1()
            .min_w_0()
            .child(preview);
        observed(line)
    };
    let copy = {
        let tab = tab.downgrade();
        button(
            theme,
            FocusId::new(format!("{PREFIX}.copy")),
            copy_label,
            ButtonVariant::Secondary,
            can_copy,
            move |_, cx| {
                tab.update(cx, SteamOptionsTab::copy).ok();
            },
            focus,
            window,
            cx,
        )
    };
    section
        .body(
            div()
                .flex()
                .items_start()
                .gap(theme.spacing(12.0))
                .child(line)
                .child(copy)
                .into_any_element(),
        )
        .build(theme)
}
