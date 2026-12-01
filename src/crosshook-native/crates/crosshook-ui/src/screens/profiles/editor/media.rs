//! Media section: custom art paths with their art source, and the launcher
//! icon. Previews, import and SteamGridDB fetch replace the art inputs in
//! M2-08 (YAN-819).

use crosshook_view_model::profile::editor::{ArtSource, ProfileField};
use crosshook_widgets::theme::styles::{self, ButtonVariant, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    Styled as _, Window,
};

use super::{field_focus_id, ProfileEditorView, ID_PREFIX};
use crate::bridge::ProfileEditorIntent as I;

/// Classic's Game Art help text.
const GAME_ART_HELP: &str =
    "Custom art overrides auto-downloaded images. Without a Steam App ID, custom art is the only source.";

impl ProfileEditorView {
    /// The "Game Art" heading and help.
    pub(super) fn media_intro(&self, theme: &Theme) -> Vec<AnyElement> {
        vec![
            Self::subheading(theme, "Game Art"),
            styles::text(theme, TextRole::Caption)
                .apply(div())
                .text_color(theme.color(ColorToken::TextSubtle))
                .child(GAME_ART_HELP)
                .into_any_element(),
        ]
    }

    /// One art slot: its source badge, the path input and Clear.
    pub(super) fn art_field(
        &mut self,
        field: ProfileField,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let source = self.editor.art_source(field);
        let input = self.text_input(field, window, cx);
        let clear = (source == ArtSource::Custom).then(|| {
            self.button(
                format!("{}.clear", field_focus_id(field).as_str()),
                "Clear",
                ButtonVariant::Secondary,
                self.editor.is_editable(field),
                I::SetText {
                    field,
                    value: String::new(),
                },
                window,
                cx,
            )
        });
        let badge = styles::text(theme, TextRole::Caption)
            .apply(div())
            .debug_selector({
                let id = format!("{ID_PREFIX}.art-source.{}", field.id());
                move || id
            })
            .child(source.label());
        self.field_frame(field)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(theme.spacing(6.0))
                    .child(badge)
                    .child(input)
                    .children(clear),
            )
            .into_any_element()
    }
}
