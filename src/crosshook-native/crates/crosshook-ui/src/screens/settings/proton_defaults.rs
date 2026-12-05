//! Proton Manager defaults (Classic `ProtonManagerDefaultsSection`):
//! provider, install root and catalog behaviour. The provider and
//! install-root selects list the live catalog and trusted roots the
//! page fetched (runtime-only), with Classic's Auto entries and
//! "saved but unavailable" fallback.

use crosshook_view_model::settings::live_lists::{install_root_choices, provider_choices};
use crosshook_view_model::settings::{SettingsEdit, SettingsSection};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::theme::Theme;
use gpui::{AnyElement, Context, Window};

use super::SettingsScreen;

impl SettingsScreen {
    pub(super) fn proton_defaults_section(
        &mut self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let draft = self.vm.draft().clone();
        let live_data = self.vm.live().cloned();
        let live = live_data.as_ref();
        let rows = vec![
            self.live_select_row(
                "settings.proton.provider",
                "Default provider",
                provider_choices(live, &draft.proton_provider),
                &draft.proton_provider,
                "These settings control the native Proton download manager. They do not affect the legacy ProtonUp-Qt advisory suggestions.",
                SettingsEdit::ProtonProvider,
                focus,
                window,
                cx,
            ),
            self.live_select_row(
                "settings.proton.install-root",
                "Default install root",
                install_root_choices(live, &draft.proton_install_root),
                &draft.proton_install_root,
                "",
                SettingsEdit::ProtonInstallRoot,
                focus,
                window,
                cx,
            ),
            self.checkbox_row(
                "settings.proton.prereleases",
                "Include prereleases",
                "Include GitHub prereleases in the Proton catalog.",
                draft.proton_include_prereleases,
                SettingsEdit::ProtonPrereleases,
                theme,
                focus,
                window,
                cx,
            ),
            self.checkbox_row(
                "settings.proton.auto-suggest",
                "ProtonUp runtime suggestions",
                "Show ProtonUp runtime suggestions for community profiles.",
                draft.proton_auto_suggest,
                SettingsEdit::ProtonAutoSuggest,
                theme,
                focus,
                window,
                cx,
            ),
            self.text_row(
                "settings.proton.binary-path",
                "ProtonUp binary path",
                draft.proton_binary_path.clone(),
                "Empty = auto-detect",
                "",
                None,
                SettingsEdit::ProtonBinaryPath,
                focus,
                window,
                cx,
            ),
        ];
        self.section_card(
            theme,
            "Proton Manager",
            SettingsSection::ProtonDefaults,
            focus,
            window,
            cx,
            rows,
        )
    }
}
