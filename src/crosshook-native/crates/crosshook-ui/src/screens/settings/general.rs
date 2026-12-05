//! General: startup behaviour, new-profile defaults (Classic
//! `StartupSection` + `NewProfileDefaultsSection`), "Run setup wizard" (YAN-870; Classic
//! has no such control) and the dismissed tips block that restores the readiness nags
//! (YAN-904).

use crosshook_view_model::settings::{SettingsEdit, SettingsSection};
use crosshook_widgets::focus::{A11y, FocusId, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::form::SelectOption;
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, TextRole};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, Context, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Styled as _, Window,
};

use super::SettingsScreen;
use crate::screens::nag_board::NagBoard;

/// Focus id of General's "Reset dismissed tips" button (YAN-904).
pub const RESET_TIPS_ID: &str = "settings.general.reset-tips";
/// The button's label while the reset runs.
const RESETTING: &str = "Resetting…";
/// The button's label otherwise.
const RESET_TIPS: &str = "Reset dismissed tips";
/// Focus id of the "Check again" button, shown when the probe after a reset failed
/// (YAN-2827).
pub const RETRY_PROBE_ID: &str = "settings.general.retry-readiness";
/// The retry button's label.
const RETRY_PROBE: &str = "Check again";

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
            .apply(div().id("button-face"), true)
            .flex()
            .items_center()
            .justify_center()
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
        rows.extend(self.dismissed_tips(theme, focus, window, cx));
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

    /// The "Dismissed tips" row (YAN-904), under "Last used profile": the button that
    /// restores the umu, Steam Deck and host-tool reminders the user dismissed. Absent
    /// without a board. No confirm dialog: restoring is undone by dismissing again, and
    /// the board toasts when the write fails. A failed probe is reported here as its
    /// message, since the block is where the user looks for the nags' state; when that
    /// probe was the one after a reset, a "Check again" button runs it again (YAN-2827).
    fn dismissed_tips(
        &mut self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let board = self.nags.clone()?;
        let (label, enabled, load_error, retry) = {
            let registry = board.read(cx).registry();
            let label = if registry.is_resetting() {
                RESETTING
            } else {
                RESET_TIPS
            };
            (
                label,
                registry.can_reset(),
                registry.load_error().map(|e| e.message.clone()),
                registry.needs_retry(),
            )
        };
        let button = self.command_button(
            RESET_TIPS_ID,
            label,
            enabled,
            SettingsScreen::reset_dismissed_tips,
            focus,
            window,
            cx,
        );
        let mut body = div()
            .flex()
            .flex_col()
            .gap(theme.spacing(8.0))
            .items_start()
            .child(super::advanced::caption(
                theme,
                "Restore the umu, Steam Deck and host-tool reminders you dismissed.",
            ))
            .child(button);
        if let Some(error) = load_error {
            body = body.child(super::advanced::caption(theme, error));
        }
        // The restored umu and Steam Deck tips stay missing until a probe succeeds, so
        // the user can run it again instead of waiting for the next resync.
        if retry {
            body = body.child(self.command_button(
                RETRY_PROBE_ID,
                RETRY_PROBE,
                true,
                SettingsScreen::retry_readiness_probe,
                focus,
                window,
                cx,
            ));
        }
        Some(
            div()
                .flex()
                .gap(theme.spacing(12.0))
                .child(
                    styles::text(theme, TextRole::Caption)
                        .apply(div())
                        .min_w(theme.spacing(160.0))
                        .child("Dismissed tips"),
                )
                .child(body)
                .into_any_element(),
        )
    }

    /// Restores every dismissed tip through the nag board.
    pub(super) fn reset_dismissed_tips(&mut self, cx: &mut Context<Self>) {
        if let Some(board) = &self.nags {
            board.update(cx, NagBoard::reset);
        }
    }

    /// Runs the readiness probe again through the nag board.
    pub(super) fn retry_readiness_probe(&mut self, cx: &mut Context<Self>) {
        if let Some(board) = &self.nags {
            board.update(cx, NagBoard::retry_probe);
        }
    }
}
