//! Prefix Dependencies defaults (Classic `PrefixDependenciesSection`):
//! winetricks/protontricks binary and first-launch auto-install.

use crosshook_view_model::settings::live_lists::protontricks_status;
use crosshook_view_model::settings::{PageIntent, SettingsEdit, SettingsSection};
use crosshook_widgets::focus::{A11y, FocusId, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::parts::{observed, text_line};
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, AnyElement, Context, InteractiveElement as _, IntoElement as _, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window,
};

use super::SettingsScreen;
use crate::platform::dialogs::FileDialogRequest;

impl SettingsScreen {
    pub(super) fn prefix_deps_section(
        &mut self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let draft = self.vm.draft().clone();
        let input = self.text_row(
            "settings.prefix-deps.binary-path",
            "Winetricks/Protontricks Binary Path",
            draft.protontricks_path.clone(),
            "/usr/bin/protontricks",
            "If left empty, CrossHook auto-detects winetricks/protontricks on the host PATH, including when CrossHook runs as a Flatpak.",
            None,
            SettingsEdit::ProtontricksPath,
            focus,
            window,
            cx,
        );
        let browse = self.browse_button(
            "settings.prefix-deps.browse",
            FileDialogRequest::open_file("Select winetricks or protontricks binary"),
            focus,
            window,
            cx,
        );
        let path_row = div()
            .flex()
            .items_start()
            .gap(theme.spacing(8.0))
            .child(div().flex_1().child(input))
            .child(browse)
            .into_any_element();
        let mut rows = vec![path_row];
        // Classic's detection line: shown once detection answers, hidden
        // when it failed.
        if let Some((found, text)) = protontricks_status(self.vm.live()) {
            let token = if found {
                ColorToken::Success
            } else {
                ColorToken::Warning
            };
            // `aria-live="polite"` in Classic: a named Status line.
            rows.push(observed(
                div()
                    .id("settings.prefix-deps.detection")
                    .role(gpui::Role::Status)
                    .aria_label(text.clone())
                    .text_color(theme.color(token))
                    .child(text_line(theme, TextRole::Caption, &text)),
            ));
        }
        rows.push(
            self.checkbox_row(
                "settings.prefix-deps.auto-install",
                "Auto-install prefix dependencies on first launch",
                "When enabled, CrossHook will automatically install any required winetricks/protontricks dependencies into the Wine prefix before launching for the first time.",
                draft.auto_install_prefix_deps,
                SettingsEdit::AutoInstallDeps,
                theme,
                focus,
                window,
                cx,
            ),
        );
        self.section_card(
            theme,
            "Prefix Dependencies",
            SettingsSection::PrefixDeps,
            focus,
            window,
            cx,
            rows,
        )
    }

    /// Browse button wired to the portal picker; the pick returns as a
    /// `ProtontricksPicked` intent (the runner declines picker effects).
    pub(super) fn browse_button(
        &mut self,
        id: &'static str,
        request: FileDialogRequest,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = Theme::global(cx).clone();
        let face = styles::button(&theme, ButtonVariant::Secondary, ButtonSize::Compact)
            .apply(div().id("button-face"), true)
            .flex()
            .items_center()
            .justify_center()
            .child("Browse…");
        let dialogs = self.dialogs.clone();
        let overlays = self.overlays.clone();
        let view = cx.weak_entity();
        Focusable::new(
            FocusId::from(id),
            Zone::Content,
            A11y::new(Role::Button, "Browse"),
            face,
        )
        .on_activate(move |_, cx| {
            let overlays = overlays.clone();
            let pick = dialogs.pick(request.clone(), cx);
            let view = view.clone();
            cx.spawn(async move |cx| match pick.await {
                crate::platform::dialogs::PickOutcome::Picked(paths) => {
                    if let Some(path) = paths.into_iter().next() {
                        let text = path.host_path().display().to_string();
                        view.update(cx, |view, cx| {
                            view.dispatch(PageIntent::ProtontricksPicked(text), cx);
                        })
                        .ok();
                    }
                }
                crate::platform::dialogs::PickOutcome::Cancelled => {}
                _ => {
                    cx.update(|cx| {
                        overlays.toast(
                            crosshook_widgets::overlay::ToastSpec::error(
                                "Cannot open the file picker",
                            )
                            .body("You can still type the path instead."),
                            cx,
                        );
                    });
                }
            })
            .detach();
        })
        .build(focus, window, cx)
    }
}
