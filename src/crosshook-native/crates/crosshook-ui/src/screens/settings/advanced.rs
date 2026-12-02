//! Advanced shell (M3-06 owns the slot; umu controls and background
//! protection land in M3-10). No editable controls yet: the section is
//! navigable so history and focus already include it.

use crosshook_view_model::settings::SettingsSection;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::theme::styles::{self, TextRole};
use crosshook_widgets::theme::Theme;
use gpui::{div, AnyElement, Context, IntoElement as _, ParentElement as _, Window};

use super::SettingsScreen;

impl SettingsScreen {
    pub(super) fn advanced_section(
        &mut self,
        theme: &Theme,
        _focus: &mut FocusLayer,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> AnyElement {
        let rows = vec![
            styles::text(theme, TextRole::Body)
                .apply(div())
                .child("Advanced controls — umu cache maintenance and background protection — land in M3-10. This slot keeps the section in navigation and history.")
                .into_any_element(),
        ];
        self.section_card(
            theme,
            "Advanced",
            SettingsSection::Advanced,
            _focus,
            _window,
            _cx,
            rows,
        )
    }
}
