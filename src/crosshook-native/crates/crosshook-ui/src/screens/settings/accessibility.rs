//! Accessibility: high contrast, motion and controller mode (Classic
//! `AccessibilitySection` + `[ui] controller_mode`). All apply live.

use crosshook_view_model::settings::{
    ContrastChoice, ControllerChoice, MotionChoice, SettingsEdit, SettingsSection,
};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::form::SelectOption;
use crosshook_widgets::theme::Theme;
use gpui::{AnyElement, Context, Window};

use super::SettingsScreen;

impl SettingsScreen {
    pub(super) fn accessibility_section(
        &mut self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let draft = self.vm.draft().clone();
        let rows = vec![
            self.select_row(
                "settings.accessibility.contrast",
                "High contrast",
                ContrastChoice::ALL
                    .iter()
                    .map(|c| SelectOption::new(*c, c.label()))
                    .collect(),
                Some(&draft.contrast),
                "Applies live through the theme, without a restart.",
                SettingsEdit::Contrast,
                focus,
                window,
                cx,
            ),
            self.select_row(
                "settings.accessibility.motion",
                "Motion",
                MotionChoice::ALL
                    .iter()
                    .map(|c| SelectOption::new(*c, c.label()))
                    .collect(),
                Some(&draft.motion),
                "Auto follows the system reduced-motion preference where available.",
                SettingsEdit::Motion,
                focus,
                window,
                cx,
            ),
            self.select_row(
                "settings.accessibility.controller",
                "Controller mode",
                ControllerChoice::ALL
                    .iter()
                    .map(|c| SelectOption::new(*c, c.label()))
                    .collect(),
                Some(&draft.controller),
                "Auto uses Steam Deck and gamescope detection. Applies live.",
                SettingsEdit::Controller,
                focus,
                window,
                cx,
            ),
        ];
        self.section_card(
            theme,
            "Accessibility",
            SettingsSection::Accessibility,
            focus,
            window,
            cx,
            rows,
        )
    }
}
