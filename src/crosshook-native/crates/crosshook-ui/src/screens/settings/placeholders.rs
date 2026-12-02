//! Placeholder slots for later issues: M4-08 (Manage Launchers) and
//! M3-09 (Storage Health, Diagnostic Export). Unwired by design: the
//! nav entry and history location exist, the pane names the owner and
//! offers no controls, so the owning issue only fills the builder.

use crosshook_view_model::settings::SettingsSection;
use crosshook_widgets::theme::styles::{self, TextRole};
use crosshook_widgets::theme::Theme;
use gpui::{div, AnyElement, IntoElement as _, ParentElement as _, Styled as _};

use super::SettingsScreen;

impl SettingsScreen {
    pub(super) fn placeholder_section(
        &mut self,
        theme: &Theme,
        section: SettingsSection,
    ) -> AnyElement {
        let owner = section.placeholder_owner().unwrap_or("a later issue");
        styles::surface(theme, styles::SurfaceKind::Card)
            .apply(div())
            .flex()
            .flex_col()
            .gap(theme.spacing(12.0))
            .p(theme.spacing(16.0))
            .child(
                styles::text(theme, TextRole::Heading)
                    .apply(div())
                    .child(section.title()),
            )
            .child(
                styles::text(theme, TextRole::Body)
                    .apply(div())
                    .child(format!(
                        "This section lands in {owner}. The slot is part of the Settings framework so navigation, focus and history already cover it."
                    )),
            )
            .into_any_element()
    }
}
