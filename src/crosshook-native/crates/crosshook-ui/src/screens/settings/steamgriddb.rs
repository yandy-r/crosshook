//! SteamGridDB API key (Classic `SteamGridDbSection`): masked input
//! with reveal, saved only through the dedicated service call. The key
//! is a [`Secret`]; it never reaches a log or `Debug` output.

use crosshook_view_model::settings::{PageIntent, SettingsEdit, SettingsSection};
use crosshook_view_model::Secret;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::form::{Field, SecretInput};
use crosshook_widgets::theme::styles::{self, TextRole};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, Context, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Styled as _, Window,
};

use super::SettingsScreen;
use crate::platform::links::open_link;

impl SettingsScreen {
    pub(super) fn steamgriddb_section(
        &mut self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let draft_key = self.vm.draft().steamgriddb_key.clone();
        let has_key = self.vm.snapshot().has_steamgriddb_key;
        let secret_state = self.secret.clone();
        let view = cx.weak_entity();
        let input = SecretInput::new("settings.steamgriddb.key", &secret_state, &draft_key)
            .label(if has_key {
                "Replace API Key"
            } else {
                "API Key"
            })
            .on_change(move |secret: Secret, _, cx| {
                view.update(cx, |view, cx| view.edit(SettingsEdit::SteamKey(secret), cx))
                    .ok();
            })
            .placeholder(if has_key {
                "Enter new key to replace the existing one"
            } else {
                "Enter your SteamGridDB API key"
            })
            .build(focus, window, cx);
        let field = Field::new(
            "settings.steamgriddb.key",
            if has_key {
                "Replace API Key"
            } else {
                "API Key"
            },
        )
        .help("Enter your SteamGridDB API key to fetch higher-quality cover art for your game profiles. When set, CrossHook will try SteamGridDB before falling back to Steam CDN images.")
        .child(input);
        let mut rows: Vec<AnyElement> = vec![
            Self::readonly_row(
                theme,
                "Key status",
                if has_key {
                    "Key is set".to_owned()
                } else {
                    "No key configured".to_owned()
                },
            ),
            field.into_any_element(),
        ];
        let can_save = !self.vm.draft().steamgriddb_key.expose().trim().is_empty();
        rows.push(self.action_button(
            "settings.steamgriddb.save".to_owned(),
            "Save",
            can_save,
            PageIntent::SaveSteamKey,
            focus,
            window,
            cx,
        ));
        if has_key {
            rows.push(self.action_button(
                "settings.steamgriddb.clear".to_owned(),
                "Clear API key",
                true,
                PageIntent::ClearSteamKey,
                focus,
                window,
                cx,
            ));
        }
        if let Some(notice) = self.vm.steam_key_notice() {
            rows.push(
                styles::text(theme, TextRole::Body)
                    .apply(div())
                    .child(notice)
                    .into_any_element(),
            );
        }
        if let Some(error) = self.vm.steam_key_error().map(ToOwned::to_owned) {
            rows.push(
                styles::text(theme, TextRole::Body)
                    .apply(div())
                    .child(error)
                    .into_any_element(),
            );
        }
        // Get-a-key link through the allow-listed OpenURI adapter.
        let links = self.links.clone();
        let overlays = self.overlays.clone();
        let get_key = {
            let theme = theme.clone();
            let face = styles::button(
                &theme,
                crosshook_widgets::theme::styles::ButtonVariant::Secondary,
                crosshook_widgets::theme::styles::ButtonSize::Compact,
            )
            .apply(div().id("button-face"), true)
            .flex()
            .items_center()
            .justify_center()
            .child("Get API Key at steamgriddb.com ↗");
            crosshook_widgets::focus::Focusable::new(
                crosshook_widgets::focus::FocusId::from("settings.steamgriddb.get-key"),
                crosshook_widgets::focus::Zone::Content,
                crosshook_widgets::focus::A11y::new(
                    crosshook_widgets::focus::Role::Button,
                    "Get API Key at steamgriddb.com",
                ),
                face,
            )
            .on_activate(move |_, cx| {
                open_link(links.clone(), &overlays, "https://www.steamgriddb.com/", cx).detach();
            })
            .build(focus, window, cx)
        };
        rows.push(get_key);
        rows.push(
            styles::text(theme, TextRole::Caption)
                .apply(div())
                .child("The key is stored in settings.toml. Avoid syncing this file to public repositories.")
                .into_any_element(),
        );
        let _ = div();
        self.section_card(
            theme,
            "SteamGridDB",
            SettingsSection::SteamGridDb,
            focus,
            window,
            cx,
            rows,
        )
    }
}
