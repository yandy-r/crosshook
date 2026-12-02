//! General: startup behaviour and new-profile defaults (Classic
//! `StartupSection` + `NewProfileDefaultsSection`), plus "Run setup wizard" (YAN-870; Classic
//! has no such control).

use crosshook_view_model::settings::{SettingsEdit, SettingsSection};
use crosshook_widgets::focus::{A11y, FocusId, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::form::SelectOption;
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, TextRole};
use crosshook_widgets::theme::Theme;
use gpui::{div, AnyElement, Context, IntoElement as _, ParentElement as _, Styled as _, Window};

use super::SettingsScreen;

/// Focus id of the Run setup wizard button.
pub const SETUP_WIZARD_ID: &str = "settings.general.setup-wizard";

impl SettingsScreen {
    /// The row that reopens the onboarding wizard in create mode: a button with its help under
    /// it, drawn only when the shell gave the page the callback.
    fn setup_wizard_row(
        &self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let open = self.setup_wizard.clone()?;
        const LABEL: &str = "Run setup wizard";
        let face = styles::button(theme, ButtonVariant::Secondary, ButtonSize::Compact)
            .apply(div().flex().items_center().justify_center())
            .child(LABEL);
        let button = Focusable::new(
            FocusId::from(SETUP_WIZARD_ID),
            Zone::Content,
            A11y::new(Role::Button, LABEL),
            face,
        )
        .on_activate(move |window, cx| open(window, cx))
        .build(focus, window, cx);
        Some(
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap(theme.spacing(4.0))
                .child(button)
                .child(
                    styles::text(theme, TextRole::Caption).apply(div()).child(
                        "Walk through creating a game profile again, with the system checks.",
                    ),
                )
                .into_any_element(),
        )
    }

    pub(super) fn general_section(
        &mut self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let draft = self.vm.draft().clone();
        let snapshot = self.vm.snapshot().clone();
        let mut rows = vec![
            self.checkbox_row(
                "settings.general.auto-load",
                "Auto-load last profile",
                "When enabled, CrossHook should reopen the most recently used profile on startup if it still exists.",
                draft.auto_load_last_profile,
                SettingsEdit::AutoLoad,
                theme,
                focus,
                window,
                cx,
            ),
            Self::readonly_row(
                theme,
                "Last used profile",
                if snapshot.last_used_profile.trim().is_empty() {
                    "No profile selected".to_owned()
                } else {
                    snapshot.last_used_profile.clone()
                },
            ),
            self.text_row(
                "settings.general.proton-path",
                "Default Proton path",
                draft.default_proton_path.clone(),
                "/path/to/proton",
                "Applied when you save a profile for the first time (new name). Empty keeps CrossHook's built-in detection.",
                None,
                SettingsEdit::DefaultProtonPath,
                focus,
                window,
                cx,
            ),
            self.select_row(
                "settings.general.launch-method",
                "Default launch method",
                vec![
                    SelectOption::new(String::new(), "Auto (from game / Steam)"),
                    SelectOption::new("proton_run".to_owned(), "proton_run"),
                    SelectOption::new("steam_applaunch".to_owned(), "steam_applaunch"),
                    SelectOption::new("native".to_owned(), "native"),
                ],
                Some(&draft.default_launch_method),
                "",
                SettingsEdit::DefaultLaunchMethod,
                focus,
                window,
                cx,
            ),
            self.select_row(
                "settings.general.trainer-mode",
                "Default trainer loading mode",
                vec![
                    SelectOption::new("source_directory".to_owned(), "source_directory"),
                    SelectOption::new("copy_to_prefix".to_owned(), "copy_to_prefix"),
                ],
                Some(&draft.default_trainer_loading_mode),
                "",
                SettingsEdit::DefaultTrainerMode,
                focus,
                window,
                cx,
            ),
            self.text_row(
                "settings.general.preset-id",
                "Default bundled optimization preset id",
                draft.default_bundled_preset_id.clone(),
                "e.g. preset id from metadata catalog",
                "",
                None,
                SettingsEdit::DefaultBundledPreset,
                focus,
                window,
                cx,
            ),
        ];
        rows.extend(self.setup_wizard_row(theme, focus, window, cx));
        self.section_card(
            theme,
            "General",
            SettingsSection::General,
            focus,
            window,
            cx,
            rows,
        )
    }
}
