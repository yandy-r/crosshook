//! Profiles: storage directory override and config-history retention
//! (Classic `ProfilesSection`). The directory applies on restart.

use crosshook_view_model::settings::{PageIntent, SettingsEdit, SettingsSection};
use crosshook_widgets::focus::{A11y, FocusId, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, TextRole};
use crosshook_widgets::theme::Theme;
use gpui::{div, AnyElement, Context, IntoElement as _, ParentElement as _, Styled as _, Window};

use super::SettingsScreen;
use crate::platform::dialogs::FileDialogRequest;

impl SettingsScreen {
    pub(super) fn profiles_section(
        &mut self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let draft = self.vm.draft().clone();
        let snapshot = self.vm.snapshot().clone();
        let history_error = self.vm.field_error("config_history_max_revisions");
        let input = self.text_row(
            "settings.profiles.directory",
            "Profiles directory override",
            draft.profiles_directory.clone(),
            "Empty = default (~/.config/crosshook/profiles)",
            "Leave empty to use the default directory under your CrossHook config folder.",
            None,
            SettingsEdit::ProfilesDirectory,
            focus,
            window,
            cx,
        );
        let browse = self.directory_browse_button(focus, window, cx);
        let path_row = div()
            .flex()
            .items_start()
            .gap(theme.spacing(8.0))
            .child(div().flex_1().child(input))
            .child(browse)
            .into_any_element();
        let mut rows = vec![
            path_row,
            Self::readonly_row(
                theme,
                "Active (this session)",
                snapshot.active_profiles_directory.clone(),
            ),
            Self::readonly_row(
                theme,
                "Resolved from settings",
                snapshot.resolved_profiles_directory.clone(),
            ),
        ];
        if snapshot.profiles_requires_restart {
            rows.push(
                styles::text(theme, TextRole::Body)
                    .apply(div())
                    .child("Restart CrossHook to use the resolved profiles directory as the active store.")
                    .into_any_element(),
            );
        }
        rows.push(self.text_row(
            "settings.profiles.history-limit",
            "Config history retention (per profile)",
            draft.config_history_text.clone(),
            "20",
            "Older snapshots are pruned on the next profile save after exceeding this limit.",
            history_error,
            SettingsEdit::ConfigHistory,
            focus,
            window,
            cx,
        ));
        self.section_card(
            theme,
            "Profiles",
            SettingsSection::Profiles,
            focus,
            window,
            cx,
            rows,
        )
    }

    fn directory_browse_button(
        &mut self,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = Theme::global(cx).clone();
        let face = styles::button(&theme, ButtonVariant::Secondary, ButtonSize::Compact)
            .apply(div().flex().items_center().justify_center())
            .child("Browse…");
        let dialogs = self.dialogs.clone();
        let overlays = self.overlays.clone();
        let view = cx.weak_entity();
        Focusable::new(
            FocusId::from("settings.profiles.browse"),
            Zone::Content,
            A11y::new(Role::Button, "Browse for profiles directory"),
            face,
        )
        .on_activate(move |_, cx| {
            let overlays = overlays.clone();
            let pick = dialogs.pick(
                FileDialogRequest::open_directory("Select profiles directory"),
                cx,
            );
            let view = view.clone();
            cx.spawn(async move |cx| {
                match pick.await {
                    crate::platform::dialogs::PickOutcome::Picked(paths) => {
                        if let Some(path) = paths.into_iter().next() {
                            let text = path.display().to_string();
                            view.update(cx, |view, cx| {
                                view.dispatch(PageIntent::ProfilesDirectoryPicked(text), cx);
                            })
                            .ok();
                        }
                    }
                    crate::platform::dialogs::PickOutcome::Cancelled => {}
                    _ => {
                        cx.update(|cx| {
                            overlays.toast(
                                crosshook_widgets::overlay::ToastSpec::error(
                                    "Cannot open the folder picker",
                                )
                                .body("You can still type the path instead."),
                                cx,
                            );
                        });
                    }
                }
            })
            .detach();
        })
        .build(focus, window, cx)
    }
}
