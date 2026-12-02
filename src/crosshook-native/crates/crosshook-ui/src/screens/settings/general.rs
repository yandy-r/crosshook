//! General: startup behaviour and new-profile defaults (Classic
//! `StartupSection` + `NewProfileDefaultsSection`).

use crosshook_view_model::settings::{SettingsEdit, SettingsSection};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::form::SelectOption;
use crosshook_widgets::theme::Theme;
use gpui::{AnyElement, Context, Window};

use super::SettingsScreen;

impl SettingsScreen {
    pub(super) fn general_section(
        &mut self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let draft = self.vm.draft().clone();
        let snapshot = self.vm.snapshot().clone();
        let rows = vec![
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
