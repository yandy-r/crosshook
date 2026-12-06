//! The shared form and its standalone scroll and overlay host.

use crosshook_view_model::profile::editor::{EditorSection, LoadState, ProfileField};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::form::{Tab, TabStrip};
use crosshook_widgets::theme::styles::{self, SurfaceKind, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, Context, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, Window,
};

use super::{backdrop, in_body, ProfileEditorView, ID_PREFIX};
use crate::bridge::ProfileEditorIntent;

impl ProfileEditorView {
    /// The editor's name field for a host with a separate details step.
    pub(crate) fn build_name_field(
        &mut self,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.text_field(ProfileField::ProfileName, focus, window, cx)
    }

    /// Draws the form in the parent page's focus and scroll scope.
    pub(crate) fn build_embedded(
        &mut self,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        self.build_form(focus, window, cx, false)
    }

    fn build_form(
        &mut self,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
        standalone: bool,
    ) -> gpui::Div {
        self.apply_signals(window, cx);
        self.sync_art(window, cx);
        let theme = Theme::global(cx).clone();
        let toolbar = self
            .toolbar
            .clone()
            .map(|toolbar| toolbar(self.is_actionable(), focus, window, cx));
        let header = self.header(&theme, focus, window, cx);
        let notices = self.notices(&theme, focus, window, cx);
        let show_form =
            self.editor.is_open() && (standalone || self.editor.load_state() == &LoadState::Ready);
        let body = show_form.then(|| {
            let tabs = self.tabs(focus, window, cx);
            let section = self.section(self.editor.section(), &theme, &[], focus, window, cx);
            let footer = self.footer(&theme, focus, window, cx);
            (tabs, section, footer)
        });
        div()
            .debug_selector(|| ID_PREFIX.into())
            .w_full()
            .when(standalone, gpui::Styled::h_full)
            .flex()
            .flex_col()
            .gap(theme.spacing(16.0))
            .p(theme.spacing(24.0))
            .bg(theme.color(ColorToken::Bg))
            .text_color(theme.color(ColorToken::Text))
            .children(toolbar)
            .child(header)
            .children(notices)
            .when_some(body, |root, (tabs, section, footer)| {
                let body = div().id(format!("{ID_PREFIX}.body")).child(section);
                let body = body.when(standalone, |body| {
                    body.flex_1()
                        .overflow_y_scroll()
                        .track_scroll(&self.body_scroll)
                });
                root.child(tabs).child(body).child(footer)
            })
            .child(self.announcer.view())
    }

    /// Draws exactly one section of a new profile for a host that has its own
    /// chrome (the onboarding wizard's stages): the advisory notices and the
    /// form-error banner, then `section`, with no header, tab strip or Save
    /// footer. Shares [`Self::notices`] and [`Self::section`] with the form, so
    /// the stage is the editor's own section, not a second copy of it.
    ///
    /// Controls register in `focus`, so the host draws this inside the focus
    /// scope it wants them in.
    pub(crate) fn build_section(
        &mut self,
        section: EditorSection,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.build_sections(std::slice::from_ref(&section), &[], focus, window, cx)
    }

    /// Draws section bodies together with a single copy of the editor's notices
    /// and announcer. Hosts supply their own chrome and focus scope.
    pub(crate) fn build_sections(
        &mut self,
        sections: &[EditorSection],
        excluded_fields: &[ProfileField],
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.apply_signals(window, cx);
        self.sync_art(window, cx);
        let theme = Theme::global(cx).clone();
        let notices = self.notices(&theme, focus, window, cx);
        let ready = self.editor.is_open() && self.editor.load_state() == &LoadState::Ready;
        let bodies = sections
            .iter()
            .copied()
            .filter(|_| ready)
            .map(|section| {
                let body = self.section(section, &theme, excluded_fields, focus, window, cx);
                if sections.len() == 1 {
                    body
                } else {
                    div()
                        .id(section.label())
                        .flex()
                        .flex_col()
                        .gap(theme.spacing(8.0))
                        .child(
                            styles::text(&theme, TextRole::Heading)
                                .apply(div())
                                .child(section.label()),
                        )
                        .child(body)
                        .into_any_element()
                }
            })
            .collect::<Vec<_>>();
        div()
            .debug_selector(|| format!("{ID_PREFIX}.stage"))
            .w_full()
            .flex()
            .flex_col()
            .gap(theme.spacing(16.0))
            .children(notices)
            .children(bodies)
            .child(self.announcer.view())
            .into_any_element()
    }

    /// The advisory extras (game metadata bar, runtime suggestion banner) and
    /// then the form-error banner: they sit between the header and the form in
    /// standalone, embedded and section-only hosts alike.
    fn notices(
        &mut self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        self.game_metadata_bar(theme)
            .into_iter()
            .chain(self.runtime_suggestion_banner(theme, focus, window, cx))
            .chain(self.banner(theme, cx))
            .collect()
    }

    fn tabs(
        &mut self,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tabs = self
            .editor
            .sections()
            .into_iter()
            .map(|section| Tab::new(section, section.label()))
            .collect();
        let on_select = self.sender(cx, |section: EditorSection| {
            ProfileEditorIntent::SelectSection(section)
        });
        let theme = Theme::global(cx).clone();
        let style = self.backdrop_style(&theme);
        let mut strip = TabStrip::new(format!("{ID_PREFIX}.section"), tabs, self.editor.section())
            .label("Profile sections")
            .on_select(move |section, window, cx| on_select(*section, window, cx));
        if let Some(style) = style {
            strip = strip.tint(style.accent.to_hsla(), backdrop::active_background(&style));
        }
        let tabs = strip.build(focus, window, cx);
        match style {
            Some(style) => self.draw_backdrop(tabs, &theme, style),
            None => tabs,
        }
    }

    fn header(
        &mut self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let chip = self.chip(theme, focus, window, cx);
        let title = match self.editor.saved_name() {
            Some(name) => name.to_owned(),
            None if self.editor.is_open() => "New profile".to_owned(),
            None => "No profile open".to_owned(),
        };
        let autosaved = self.autosave.is_some() && self.editor.saved_name().is_some();
        let status = match self.editor.load_state() {
            LoadState::Loading => Some("Loading profile…".to_owned()),
            LoadState::Failed(message) => Some(message.clone()),
            // The autosave chip reports a saved profile's state.
            _ if autosaved => None,
            _ if self.editor.is_saving() => Some("Saving…".to_owned()),
            _ if self.editor.is_dirty() => Some("Unsaved changes".to_owned()),
            _ => None,
        };
        div()
            .flex()
            .flex_col()
            .gap(theme.spacing(4.0))
            .child(
                styles::text(theme, TextRole::Eyebrow)
                    .apply(div())
                    .child("Profile"),
            )
            .child(
                styles::text(theme, TextRole::Heading)
                    .apply(div())
                    .debug_selector(|| format!("{ID_PREFIX}.title"))
                    .child(title),
            )
            .children(status.map(|status| {
                styles::text(theme, TextRole::Muted)
                    .apply(div())
                    .debug_selector(|| format!("{ID_PREFIX}.status"))
                    .child(status)
            }))
            .children(chip)
            .into_any_element()
    }

    /// Form-level errors and errors on fields the method hides.
    fn banner(&self, theme: &Theme, cx: &Context<Self>) -> Option<AnyElement> {
        let mut lines: Vec<String> = self.editor.hidden_field_errors();
        if let Some(error) = self.editor.form_error() {
            lines.insert(0, error.message.clone());
        }
        if lines.is_empty() {
            return None;
        }
        let name = lines.join(". ");
        let banner = styles::surface(theme, SurfaceKind::Inset)
            .apply(div())
            .id(format!("{ID_PREFIX}.banner"))
            .debug_selector(|| format!("{ID_PREFIX}.banner"))
            .p(theme.spacing(12.0))
            .text_color(theme.color(ColorToken::Danger))
            .flex()
            .flex_col()
            .gap(theme.spacing(4.0))
            .children(lines.into_iter().map(|line| div().child(line)));
        Some(
            crosshook_widgets::a11y::Region::Alert
                .named(banner, name, cx)
                .into_any_element(),
        )
    }
}

impl Render for ProfileEditorView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut focus = self.standalone_focus.take().expect("standalone editor");
        self.apply_pending_focus(&mut focus, window, cx);
        focus.begin_frame(window, cx);
        focus.track_scroll(&self.body_scroll, in_body);
        let mut root = self.build_form(&mut focus, window, cx, true);
        if let Some(overlays) = self.root_overlays.clone() {
            if let Some(layer) = overlays.render(&mut focus, window, cx) {
                root = root.child(layer);
            }
            root = overlays.install(root, cx);
        }
        let root = focus.install(
            root,
            |view: &mut Self| view.standalone_focus.as_mut().expect("standalone editor"),
            cx,
        );
        self.standalone_focus = Some(focus);
        root
    }
}
