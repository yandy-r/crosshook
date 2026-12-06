//! Media section: custom art paths with their art source, and the launcher
//! icon. Previews, portal import, cache-first SteamGridDB fetch and Clear
//! implement M2-08 (YAN-819).

use crosshook_view_model::profile::editor::{ArtAction, ArtKind, ArtSource, ProfileField};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::theme::styles::{self, ButtonVariant, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, img, AnyElement, Context, ImageSource, InteractiveElement as _, IntoElement, ObjectFit,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, StyledImage as _, Window,
};

use super::art::preview_dimensions;
use super::{field_focus_id, ProfileEditorView, ID_PREFIX};
use crate::bridge::ProfileEditorIntent as I;
use crate::media::{cover_placeholder, CoverState, PlaceholderMotion};

/// Classic's Game Art help text.
const GAME_ART_HELP: &str =
    "Custom art overrides auto-downloaded images. Without a Steam App ID, custom art is the only source.";

impl ProfileEditorView {
    /// The "Game Art" heading and help.
    pub(super) fn media_intro(
        &mut self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut elements = vec![
            Self::subheading(theme, "Game Art"),
            styles::text(theme, TextRole::Caption)
                .apply(div())
                .text_color(theme.color(ColorToken::TextSubtle))
                .child(GAME_ART_HELP)
                .into_any_element(),
        ];
        if let Some(hint) = self.editor.art_api_key_hint() {
            elements.push(
                styles::text(theme, TextRole::Caption)
                    .apply(div())
                    .id(format!("{ID_PREFIX}.media-api-key-hint"))
                    .debug_selector(|| format!("{ID_PREFIX}.media-api-key-hint"))
                    .text_color(theme.color(ColorToken::TextMuted))
                    .child(hint)
                    .into_any_element(),
            );
            elements.push(self.button(
                format!("{ID_PREFIX}.open-settings"),
                "Open Settings",
                ButtonVariant::Ghost,
                true,
                I::OpenSettings,
                focus,
                window,
                cx,
            ));
        }
        elements
    }

    /// The slot's bounded preview, with the shared loading/missing policy.
    fn art_preview(
        &mut self,
        field: ProfileField,
        kind: ArtKind,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let state = self.preview_state(field, kind, window.scale_factor(), cx);
        let id = format!("{ID_PREFIX}.preview.{}", field.id());
        let content = match state {
            Some(CoverState::Ready(cover)) => img(ImageSource::Render(cover.image))
                .size_full()
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            Some(state) => {
                let motion = PlaceholderMotion::for_state(&state, theme, cx);
                cover_placeholder(id.clone(), motion, theme)
            }
            None => cover_placeholder(id.clone(), PlaceholderMotion::Static, theme),
        };
        let (width, height) = preview_dimensions(kind);
        div()
            .id(id.clone())
            .debug_selector(move || id)
            .aria_label(format!("{} preview", field.label()))
            .w(theme.scaled(width))
            .h(theme.scaled(height))
            .overflow_hidden()
            .bg(theme.color(ColorToken::Surface1))
            .child(content)
            .into_any_element()
    }

    /// One art slot: its source badge, preview, path input and actions.
    pub(super) fn art_field(
        &mut self,
        field: ProfileField,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let source = self.editor.art_source(field);
        let kind = field.art_kind().expect("art slot field");
        let preview = self.art_preview(field, kind, theme, window, cx);
        let input = self.text_input(field, focus, window, cx);
        let action = self.editor.art_action(field);
        let import = self.button(
            format!("{}.import", field_focus_id(field).as_str()),
            if action == Some(ArtAction::Import) {
                ArtAction::Import.label()
            } else {
                "Import"
            },
            ButtonVariant::Secondary,
            self.editor.can_import_art(field),
            I::ImportArt(field),
            focus,
            window,
            cx,
        );
        let fetch = self.button(
            format!("{}.fetch", field_focus_id(field).as_str()),
            if action == Some(ArtAction::Fetch) {
                ArtAction::Fetch.label()
            } else {
                "Fetch"
            },
            ButtonVariant::Ghost,
            self.editor.can_fetch_art(field),
            I::FetchArt(field),
            focus,
            window,
            cx,
        );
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
                focus,
                window,
                cx,
            )
        });
        let notice = self.editor.art_notice(field).map(|notice| {
            let id = format!("{ID_PREFIX}.art-notice.{}", field.id());
            let text = notice.text().to_owned();
            let line = div()
                .id(id.clone())
                .debug_selector(move || id)
                .text_color(theme.color(if notice.is_error() {
                    ColorToken::Danger
                } else {
                    ColorToken::TextMuted
                }))
                .child(text.clone());
            let region = if notice.is_error() {
                crosshook_widgets::a11y::Region::Alert
            } else {
                crosshook_widgets::a11y::Region::Status
            };
            region.named(line, text, cx).into_any_element()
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
                    .child(preview)
                    .child(input)
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(theme.spacing(6.0))
                            .child(import)
                            .child(fetch)
                            .children(clear),
                    )
                    .children(notice),
            )
            .into_any_element()
    }
}
