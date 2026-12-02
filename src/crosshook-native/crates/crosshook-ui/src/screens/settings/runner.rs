//! Runner: global runner preference and umu lookup (Classic
//! `RunnerSection`), plus the effective Steam client path.

use crosshook_view_model::settings::{RunnerChoice, SettingsEdit, SettingsSection};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::form::SelectOption;
use crosshook_widgets::theme::Theme;
use gpui::{AnyElement, Context, Window};

use super::SettingsScreen;

impl SettingsScreen {
    pub(super) fn runner_section(
        &mut self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let draft = self.vm.draft().clone();
        let snapshot = self.vm.snapshot().clone();
        let rows = vec![
            self.select_row(
                "settings.runner.preference",
                "Runner (global default)",
                RunnerChoice::ALL
                    .iter()
                    .map(|c| SelectOption::new(*c, c.label()))
                    .collect(),
                Some(&draft.runner),
                "Global runner applied to every launch. Individual profiles can override this in their Runtime section.",
                SettingsEdit::Runner,
                focus,
                window,
                cx,
            ),
            self.checkbox_row(
                "settings.runner.umu-lookup",
                "umu GAMEID lookup",
                "Opt-in online (store, codename) to GAMEID lookup for umu launches.",
                draft.umu_lookup_enabled,
                SettingsEdit::UmuLookup,
                theme,
                focus,
                window,
                cx,
            ),
            Self::readonly_row(
                theme,
                "Steam client path",
                if snapshot.steam_client_path.trim().is_empty() {
                    "Not detected".to_owned()
                } else {
                    snapshot.steam_client_path.clone()
                },
            ),
            Self::readonly_row(
                theme,
                "Default Proton path",
                if draft.default_proton_path.trim().is_empty() {
                    "Built-in detection".to_owned()
                } else {
                    draft.default_proton_path.clone()
                },
            ),
        ];
        self.section_card(
            theme,
            "Runner",
            SettingsSection::Runner,
            focus,
            window,
            cx,
            rows,
        )
    }
}
