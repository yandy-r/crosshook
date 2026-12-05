//! Appearance: UI scale/density, renderer, log level, layout reset
//! and recent files (Classic `LoggingAndUiSection` + recent column).
//! Scale/density apply live; the renderer applies on restart.

use crosshook_view_model::settings::live_lists::{recent_empty_help, recent_meta, truncate_path};
use crosshook_view_model::settings::{
    DensityChoice, LogFilter, PageIntent, RendererChoice, SettingsEdit, SettingsSection,
};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::form::SelectOption;
use crosshook_widgets::parts::{observed, text_line};
use crosshook_widgets::theme::styles::{self, TextRole};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, Context, InteractiveElement as _, IntoElement as _, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Window,
};

use super::SettingsScreen;

impl SettingsScreen {
    pub(super) fn appearance_section(
        &mut self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let draft = self.vm.draft().clone();
        let snapshot = self.vm.snapshot().clone();
        let scale_error = self.vm.field_error("ui_scale");
        let recent_error = self.vm.field_error("recent_files_limit");
        let mut rows = vec![
            self.text_row(
                "settings.appearance.scale",
                "UI scale",
                draft.ui_scale_text.clone(),
                "1",
                "Scales every length and text size. Applies live.",
                scale_error,
                SettingsEdit::UiScale,
                focus,
                window,
                cx,
            ),
            self.select_row(
                "settings.appearance.density",
                "Density",
                DensityChoice::ALL
                    .iter()
                    .map(|c| SelectOption::new(*c, c.label()))
                    .collect(),
                Some(&draft.density),
                "Spacing density. Applies live; touch targets never shrink.",
                SettingsEdit::Density,
                focus,
                window,
                cx,
            ),
            self.select_row(
                "settings.appearance.renderer",
                "Renderer",
                RendererChoice::ALL
                    .iter()
                    .map(|c| SelectOption::new(*c, c.label()))
                    .collect(),
                Some(&draft.renderer),
                "Applies on restart. Software renderers are the escape hatch for GPU driver issues.",
                SettingsEdit::Renderer,
                focus,
                window,
                cx,
            ),
            Self::readonly_row(
                theme,
                "Active renderer",
                snapshot.renderer.active_text(),
            ),
            self.select_row(
                "settings.appearance.log-filter",
                "Log detail level",
                vec![
                    SelectOption::new(LogFilter::Error, "Error — critical issues only"),
                    SelectOption::new(LogFilter::Warn, "Warning — errors and warnings"),
                    SelectOption::new(LogFilter::Info, "Info — general activity (default)"),
                    SelectOption::new(LogFilter::Debug, "Debug — detailed diagnostics"),
                    SelectOption::new(LogFilter::Trace, "Trace — everything (verbose)"),
                ],
                Some(&draft.log_filter),
                "Controls how much detail appears in the backend logs. Restart the app after changing.",
                SettingsEdit::LogFilter,
                focus,
                window,
                cx,
            ),
            self.checkbox_row(
                "settings.appearance.console-expanded",
                "Start with console drawer expanded",
                "Applies on desktop and ultrawide layouts when the shell is tall enough.",
                draft.console_expanded_default,
                SettingsEdit::ConsoleExpanded,
                theme,
                focus,
                window,
                cx,
            ),
            self.text_row(
                "settings.appearance.recent-limit",
                "Recent files limit (per list)",
                draft.recent_files_limit_text.clone(),
                "10",
                "",
                recent_error,
                SettingsEdit::RecentLimit,
                focus,
                window,
                cx,
            ),
        ];
        // Recent files (Classic `RecentFilesColumn`): per list, the meta
        // line and the truncated paths up to the limit, or the empty help.
        let recent = &snapshot.recent_files;
        let limit = snapshot.recent_files_limit;
        rows.push(
            styles::text(theme, TextRole::Heading)
                .apply(div())
                .child("Recent Files")
                .into_any_element(),
        );
        for (label, paths) in [
            ("Games", &recent.game_paths),
            ("Trainers", &recent.trainer_paths),
            ("DLLs", &recent.dll_paths),
        ] {
            rows.push(Self::readonly_row(
                theme,
                label,
                recent_meta(paths.len(), limit),
            ));
            if paths.is_empty() {
                let help = recent_empty_help(label);
                rows.push(text_line(theme, TextRole::Caption, &help).into_any_element());
            }
            for (index, path) in paths.iter().take(limit as usize).enumerate() {
                // Classic's `title={path}`: the full path stays readable
                // (accessible name) when the shown one is truncated.
                let shown = truncate_path(path);
                rows.push(observed(
                    div()
                        .id(SharedString::from(format!(
                            "settings.recent.{label}.{index}"
                        )))
                        .role(gpui::Role::ListItem)
                        .aria_label(path.clone())
                        .child(text_line(theme, TextRole::Caption, &shown)),
                ));
            }
        }
        rows.push(self.action_button(
            "settings.appearance.refresh-recent".to_owned(),
            "Refresh",
            true,
            PageIntent::Refresh,
            focus,
            window,
            cx,
        ));
        rows.push(self.action_button(
            "settings.appearance.clear-recent".to_owned(),
            "Clear recent history",
            true,
            PageIntent::ClearRecentFiles,
            focus,
            window,
            cx,
        ));
        rows.push(self.action_button(
            "settings.appearance.reset-layout".to_owned(),
            "Reset layout preferences",
            true,
            PageIntent::ResetLayout,
            focus,
            window,
            cx,
        ));
        self.section_card(
            theme,
            "Appearance",
            SettingsSection::Appearance,
            focus,
            window,
            cx,
            rows,
        )
    }
}
