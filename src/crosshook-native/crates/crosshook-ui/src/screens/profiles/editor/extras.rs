//! The editor's advisory extras (YAN-2690): the game metadata bar and the
//! community runtime suggestion banner, drawn between the header and the
//! form-error banner in every host, and the umu coverage note by the Runner
//! select. Parity oracle: Classic `GameMetadataBar.tsx`,
//! `HeroProfileEditorSuggestionBanner` and `RuntimeSection.tsx`'s coverage hint.
//!
//! Everything shown comes from the view-model's selectors: the bar is
//! `game_metadata_bar()` (name, genres in store order, and `Cached` for a
//! stale lookup, also without details), the banner `runtime_suggestion_banner()`
//! (title, body, button labels, whether Install can start and the last
//! install error), the note `umu_coverage_note()` (the tooltip by the control
//! and the help line under it, beside the field's own help). Typing never
//! asks a service; the view-model does, on load and on commit, and the
//! answers land here through the same selectors.

use crosshook_view_model::profile::editor::{
    ProfileField, RuntimeSuggestionBanner, UmuPreference, METADATA_CACHED_LABEL,
    RUNTIME_SUGGESTION_DISMISS, RUNTIME_SUGGESTION_TITLE,
};
use crosshook_widgets::focus::{A11y, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::form::{Select, SelectOption};
use crosshook_widgets::icons::Icon;
use crosshook_widgets::overlay::Tooltip;
use crosshook_widgets::theme::styles::{
    self, ButtonVariant, IconSize, SurfaceKind, TextRole, Tone,
};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, Context, InteractiveElement as _, IntoElement,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window,
};

use super::{field_focus_id, ProfileEditorView, ID_PREFIX};
use crate::bridge::ProfileEditorIntent as I;

/// Debug selector of the game metadata bar.
pub(super) const METADATA_BAR: &str = "profile-editor.game-metadata";
/// Debug selector prefix of the genre chips
/// (`profile-editor.game-metadata.genre.<index>:<description>`), so a test
/// reads both the position and the exact text.
pub(super) const METADATA_GENRE: &str = "profile-editor.game-metadata.genre.";
/// Debug selector of the runtime suggestion banner.
pub(super) const SUGGESTION: &str = "profile-editor.runtime-suggestion";
/// Debug selector of the banner's Install button.
pub(super) const SUGGESTION_INSTALL: &str = "profile-editor.runtime-suggestion.install";
/// Debug selector of the banner's Dismiss button.
pub(super) const SUGGESTION_DISMISS: &str = "profile-editor.runtime-suggestion.dismiss";
/// Debug selector of the banner's install error.
pub(super) const SUGGESTION_ERROR: &str = "profile-editor.runtime-suggestion.error";

/// Accessible name of the Info control by the Runner select (Classic's
/// `InfoTooltip`).
pub(super) const UMU_INFO_LABEL: &str = "Info";
/// Focus id (and debug selector) of that control.
pub(super) const UMU_INFO: &str = "profile-editor.umu-coverage-info";

/// A small pill, as Classic's genre chips: `1px 8px` padding, full radius.
fn pill(theme: &Theme, text: &str) -> gpui::Div {
    div()
        .rounded(theme.spacing(999.0))
        .px(theme.spacing(8.0))
        .py(theme.spacing(1.0))
        .border(theme.scaled(1.0))
        .child(text.to_owned())
}

/// Makes a status element observable by headless tests, so its role and
/// accessible name can be queried (as the `Field` widget's error does).
#[cfg(feature = "test-support")]
fn observed(element: gpui::Stateful<gpui::Div>) -> impl IntoElement {
    gpui_base::TestSupportExt::test_support(element)
}

/// A text whose debug selector is the text itself, so a headless test can
/// assert that this exact text was painted (the selector is only read in
/// test builds).
fn text_line(theme: &Theme, role: TextRole, text: &str) -> gpui::Div {
    let selector = text.to_owned();
    styles::text(theme, role)
        .apply(div())
        .debug_selector(move || selector.clone())
        .child(text.to_owned())
}

impl ProfileEditorView {
    /// The game metadata bar, or `None` while the view-model hides it.
    pub(super) fn game_metadata_bar(&self, theme: &Theme) -> Option<AnyElement> {
        let bar = self.editor.game_metadata_bar()?;
        let mut genres: Vec<AnyElement> = bar
            .genres
            .iter()
            .enumerate()
            .map(|(index, genre)| {
                // The selector carries the position and the exact text.
                let selector = format!("{METADATA_GENRE}{index}:{}", genre.description);
                styles::text(theme, TextRole::Caption)
                    .apply(
                        styles::tone(theme, Tone::Neutral).apply(pill(theme, &genre.description)),
                    )
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .debug_selector(move || selector.clone())
                    .into_any_element()
            })
            .collect();
        if bar.cached {
            // Classic's `--stale` chip: muted text, no fill, a faint border.
            genres.push(
                styles::text(theme, TextRole::Caption)
                    .apply(pill(theme, METADATA_CACHED_LABEL))
                    .debug_selector(|| METADATA_CACHED_LABEL.to_owned())
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme.color(ColorToken::TextSubtle))
                    .border_color(theme.color(ColorToken::BorderMuted))
                    .into_any_element(),
            );
        }
        let element = div()
            .id(format!("{ID_PREFIX}.game-metadata"))
            .role(gpui::Role::Group)
            .aria_label("Game metadata")
            .debug_selector(|| METADATA_BAR.to_owned())
            .flex()
            .flex_col()
            .gap(theme.spacing(4.0))
            .py(theme.spacing(8.0))
            .children(
                bar.name
                    .map(|name| text_line(theme, TextRole::Body, name).into_any_element()),
            )
            .when(!genres.is_empty(), |bar| {
                bar.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(theme.spacing(4.0))
                        .children(genres),
                )
            });
        #[cfg(feature = "test-support")]
        let element = observed(element);
        Some(element.into_any_element())
    }

    /// The community runtime suggestion banner, or `None` while the
    /// view-model hides it (no `Missing` suggestion, or dismissed).
    pub(super) fn runtime_suggestion_banner(
        &mut self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let banner = self.editor.runtime_suggestion_banner()?;
        // Owned copies: the buttons need `&mut self`, the banner borrows the
        // editor.
        let RuntimeSuggestionBanner {
            body,
            install_label,
            can_install,
            error,
            ..
        } = banner;
        let error = error.map(str::to_owned);
        let install = self.button(
            SUGGESTION_INSTALL.to_owned(),
            install_label,
            ButtonVariant::Primary,
            can_install,
            I::InstallSuggestedProton,
            focus,
            window,
            cx,
        );
        let dismiss = self.button(
            SUGGESTION_DISMISS.to_owned(),
            RUNTIME_SUGGESTION_DISMISS,
            ButtonVariant::Ghost,
            true,
            I::DismissSuggestion,
            focus,
            window,
            cx,
        );
        let error = error.map(|message| {
            let line = div()
                .id(format!("{ID_PREFIX}.runtime-suggestion.error"))
                .role(gpui::Role::Alert)
                .aria_label(message.clone())
                .debug_selector(|| SUGGESTION_ERROR.to_owned())
                .text_color(theme.color(ColorToken::Danger))
                .child(message);
            #[cfg(feature = "test-support")]
            let line = observed(line);
            line.into_any_element()
        });
        let banner = styles::surface(theme, SurfaceKind::Panel)
            .apply(div())
            .id(format!("{ID_PREFIX}.runtime-suggestion"))
            .role(gpui::Role::Status)
            .aria_label(RUNTIME_SUGGESTION_TITLE)
            .debug_selector(|| SUGGESTION.to_owned())
            .flex()
            .flex_col()
            .gap(theme.spacing(10.0))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(theme.spacing(10.0))
                    .child(styles::icon(
                        theme,
                        Icon::TriangleAlert,
                        IconSize::Md,
                        ColorToken::Warning,
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(theme.spacing(4.0))
                            .child({
                                let mut title =
                                    text_line(theme, TextRole::Body, RUNTIME_SUGGESTION_TITLE);
                                title = title.font_weight(gpui::FontWeight::BOLD);
                                title
                            })
                            .child(text_line(theme, TextRole::Muted, &body)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(theme.spacing(8.0))
                    .child(install)
                    .child(dismiss),
            )
            .children(error);
        #[cfg(feature = "test-support")]
        let banner = observed(banner);
        Some(banner.into_any_element())
    }

    /// The Runner field: the select, Classic's Info tooltip beside it and the
    /// umu coverage note as a second help line under it (`umu_coverage_note`),
    /// beside the field's own help, which stays.
    pub(super) fn umu_preference_field(
        &mut self,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let field = ProfileField::UmuPreference;
        let theme = Theme::global(cx).clone();
        let global = self.editor.global_umu_preference();
        let mut options = vec![SelectOption::new(
            None,
            UmuPreference::inherit_label(global),
        )];
        options.extend(
            UmuPreference::ALL
                .iter()
                .map(|&value| SelectOption::new(Some(value), value.label())),
        );
        let selected = self.editor.draft().runtime.umu_preference;
        let note = self.editor.umu_coverage_note();
        let state = self.selects[&field].clone();
        let send = self.sender(cx, I::SetUmuPreference);
        let select = Select::new(field_focus_id(field), &state, options, Some(&selected))
            .label(field.label())
            .disabled(!self.editor.is_editable(field))
            .invalid(self.editor.field_error(field).is_some())
            .on_change(move |value: &Option<UmuPreference>, window, cx| {
                send(*value, window, cx);
            })
            .build(focus, window, cx);
        let control = match &note {
            Some(note) => {
                let info = self.coverage_info(&note.tooltip, &theme, focus, window, cx);
                div()
                    .flex()
                    .items_center()
                    .gap(theme.spacing(8.0))
                    .child(div().flex_1().child(select))
                    .child(info)
                    .into_any_element()
            }
            None => select,
        };
        let mut frame = self.field_frame(field);
        if let Some(note) = note {
            frame = frame.hint(note.hint);
        }
        frame.child(control).into_any_element()
    }

    /// Classic's `InfoTooltip`: a focusable Info control beside the Runner
    /// select whose accessible description is the coverage tooltip. With an
    /// overlay host the tooltip itself shows on hover and keyboard focus;
    /// without one (no host attached) the description alone remains.
    fn coverage_info(
        &mut self,
        tooltip: &str,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let face = styles::icon(theme, Icon::Info, IconSize::Sm, ColorToken::Info);
        let info = Focusable::new(
            UMU_INFO,
            Zone::Content,
            A11y::new(Role::Button, UMU_INFO_LABEL).description(tooltip.to_owned()),
            face,
        );
        match self.overlays.clone() {
            Some(overlays) => Tooltip::new(UMU_INFO, tooltip.to_owned())
                .wrap_focusable(&overlays, info, focus, window, cx),
            None => info.build(focus, window, cx),
        }
    }
}
