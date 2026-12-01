//! The native profile editor (M2-04): a reusable view over
//! `crosshook_view_model::profile::editor::ProfileEditor`.
//!
//! State lives in the view-model; this view draws it and turns input into
//! intents. Typing notifies only this entity (the editor subtree) and calls
//! no service. Service calls run through [`ProfileEditorEffects`] on the app
//! runtime, never on the UI thread.
//!
//! Hosting: the Profiles route and the Hero Profiles tab mount one
//! [`ProfileEditorView`] each and call [`ProfileEditorView::open`]. The view
//! owns its focus layer and live-region announcer until a host passes its
//! own (a seam for the route ports); it is not wired into navigation yet.

mod controls;
mod media;
mod runtime;
mod sections;

use std::collections::HashMap;
use std::rc::Rc;

use crosshook_view_model::profile::editor::{
    EditorSection, EditorSignal, LoadState, OpenTarget, ProfileField, ALL_FIELDS,
};
use crosshook_widgets::a11y::Announcer;
use crosshook_widgets::focus::{FocusId, FocusLayer};
use crosshook_widgets::form::{SelectState, Tab, TabStrip, TextInputState};
use crosshook_widgets::theme::styles::{self, SurfaceKind, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, AppContext as _, Context, Entity,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, ScrollHandle,
    StatefulInteractiveElement as _, Styled as _, Window,
};

use crate::bridge::{dispatch, EffectRunner, ProfileEditorIntent, ProfileEditorModel};

/// Focus id prefix of every editor control.
pub const ID_PREFIX: &str = "profile-editor";

/// Focus id of `field`'s main control (`profile-editor.<backend id>`).
pub fn field_focus_id(field: ProfileField) -> FocusId {
    FocusId::from(format!("{ID_PREFIX}.{}", field.id()))
}

/// Whether the control `id` sits in the scrolling section body: everything
/// but the section tabs and the Save footer.
fn in_body(id: &FocusId) -> bool {
    let id = id.as_str();
    let tabs = format!("{ID_PREFIX}.section");
    id != format!("{ID_PREFIX}.save") && id != tabs && !id.starts_with(&format!("{tabs}."))
}

/// The profile editor view.
pub struct ProfileEditorView {
    focus: FocusLayer,
    editor: ProfileEditorModel,
    runner: Rc<dyn EffectRunner<ProfileEditorModel>>,
    announcer: Announcer,
    texts: HashMap<ProfileField, Entity<TextInputState>>,
    selects: HashMap<ProfileField, Entity<SelectState>>,
    proton_select: Entity<SelectState>,
    dependency_input: Entity<TextInputState>,
    /// The section body's scroll position, so keyboard focus moves reveal
    /// controls below the fold.
    body_scroll: ScrollHandle,
    /// A field to focus and the frames left to try.
    pending_focus: Option<(ProfileField, u8)>,
}

/// Frames a focus request may wait for its field to be drawn.
const FOCUS_ATTEMPTS: u8 = 3;

impl ProfileEditorView {
    /// A view running effects through `runner`; loads the editor context.
    pub fn new(
        runner: Rc<dyn EffectRunner<ProfileEditorModel>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let texts = ALL_FIELDS
            .iter()
            .copied()
            .filter(|field| field.is_text())
            .map(|field| (field, cx.new(|cx| TextInputState::new(window, cx))))
            .collect();
        let selects = [
            ProfileField::LaunchMethod,
            ProfileField::UmuPreference,
            ProfileField::TrainerType,
            ProfileField::TrainerLoadingMode,
        ]
        .into_iter()
        .map(|field| (field, cx.new(|_| SelectState::new())))
        .collect();
        let mut view = Self {
            focus: FocusLayer::new(ID_PREFIX, cx),
            editor: ProfileEditorModel::default(),
            runner,
            announcer: Announcer::new(cx),
            texts,
            selects,
            proton_select: cx.new(|_| SelectState::new()),
            dependency_input: cx.new(|cx| TextInputState::new(window, cx)),
            body_scroll: ScrollHandle::new(),
            pending_focus: None,
        };
        view.send(ProfileEditorIntent::Mount, cx);
        view
    }

    /// Opens a saved profile, or a new one.
    pub fn open(&mut self, target: OpenTarget, cx: &mut Context<Self>) {
        self.send(ProfileEditorIntent::Open(target), cx);
    }

    /// The editor state (tests and hosts read selectors from it).
    pub fn editor(&self) -> &ProfileEditorModel {
        &self.editor
    }

    /// The live-region announcer the editor speaks through.
    pub fn announcer(&self) -> &Announcer {
        &self.announcer
    }

    /// The editor control holding keyboard focus, if any.
    pub fn focused(&self) -> Option<&FocusId> {
        self.focus.zones().focused()
    }

    /// The bounds of the focused control in the last frame.
    pub fn focused_rect(&self) -> Option<crosshook_widgets::focus::Rect> {
        self.focus.focused_rect()
    }

    /// Reduces `intent` and runs its effects.
    pub fn send(&mut self, intent: ProfileEditorIntent, cx: &mut Context<Self>) {
        let runner = self.runner.clone();
        dispatch(self, intent, |view| &mut view.editor, &runner, cx);
    }

    /// A callback that sends the intent `make` builds from its argument.
    fn sender<T: 'static>(
        &self,
        cx: &mut Context<Self>,
        make: impl Fn(T) -> ProfileEditorIntent + 'static,
    ) -> impl Fn(T, &mut Window, &mut gpui::App) + 'static {
        let view = cx.weak_entity();
        move |value, _, cx| {
            let intent = make(value);
            view.update(cx, |view, cx| view.send(intent, cx)).ok();
        }
    }

    /// Moves focus to a field the editor asked for. The field may only exist
    /// once the newly selected section has drawn, so a miss retries on the
    /// next frame, a bounded number of times.
    fn apply_pending_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((field, attempts)) = self.pending_focus.take() else {
            return;
        };
        let ok = self
            .focus
            .focus_and_reveal(&field_focus_id(field), window, cx);
        if !ok && attempts > 1 {
            self.pending_focus = Some((field, attempts - 1));
            cx.notify();
        }
    }

    /// Announces what the last updates asked for and queues focus requests.
    fn apply_signals(&mut self, cx: &mut Context<Self>) {
        for signal in self.editor.take_signals() {
            match signal {
                EditorSignal::Announce { message, assertive } => {
                    if assertive {
                        self.announcer.assertive(&message, cx);
                    } else {
                        self.announcer.polite(&message, cx);
                    }
                }
                EditorSignal::Focus(field) => {
                    self.pending_focus = Some((field, FOCUS_ATTEMPTS));
                    cx.notify();
                }
            }
        }
    }

    fn tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let tabs = self
            .editor
            .sections()
            .into_iter()
            .map(|section| Tab::new(section, section.label()))
            .collect();
        let on_select = self.sender(cx, |section: EditorSection| {
            ProfileEditorIntent::SelectSection(section)
        });
        TabStrip::new(format!("{ID_PREFIX}.section"), tabs, self.editor.section())
            .on_select(move |section, window, cx| on_select(*section, window, cx))
            .build(&mut self.focus, window, cx)
    }

    fn header(&self, theme: &Theme) -> AnyElement {
        let title = match self.editor.saved_name() {
            Some(name) => name.to_owned(),
            None if self.editor.is_open() => "New profile".to_owned(),
            None => "No profile open".to_owned(),
        };
        let status = match self.editor.load_state() {
            LoadState::Loading => Some("Loading profile…".to_owned()),
            LoadState::Failed(message) => Some(message.clone()),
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
            .into_any_element()
    }

    /// Form-level errors and errors on fields the method hides.
    fn banner(&self, theme: &Theme) -> Option<AnyElement> {
        let mut lines: Vec<String> = self.editor.hidden_field_errors();
        if let Some(error) = self.editor.form_error() {
            lines.insert(0, error.message.clone());
        }
        if lines.is_empty() {
            return None;
        }
        Some(
            styles::surface(theme, SurfaceKind::Inset)
                .apply(div())
                .id(format!("{ID_PREFIX}.banner"))
                .role(gpui::Role::Alert)
                .debug_selector(|| format!("{ID_PREFIX}.banner"))
                .p(theme.spacing(12.0))
                .text_color(theme.color(ColorToken::Danger))
                .flex()
                .flex_col()
                .gap(theme.spacing(4.0))
                .children(lines.into_iter().map(|line| div().child(line)))
                .into_any_element(),
        )
    }
}

impl Render for ProfileEditorView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Before `begin_frame`, which clears the last frame's controls.
        self.apply_pending_focus(window, cx);
        self.focus.begin_frame(window, cx);
        self.focus.track_scroll(&self.body_scroll, in_body);
        self.apply_signals(cx);
        let theme = Theme::global(cx).clone();
        let header = self.header(&theme);
        let banner = self.banner(&theme);
        let body = if self.editor.is_open() {
            let tabs = self.tabs(window, cx);
            let section = self.section(self.editor.section(), &theme, window, cx);
            let footer = self.footer(&theme, window, cx);
            Some((tabs, section, footer))
        } else {
            None
        };
        let root = div()
            .size_full()
            .flex()
            .flex_col()
            .gap(theme.spacing(16.0))
            .p(theme.spacing(24.0))
            .bg(theme.color(ColorToken::Bg))
            .text_color(theme.color(ColorToken::Text))
            .child(header)
            .children(banner)
            .when_some(body, |root, (tabs, section, footer)| {
                root.child(tabs)
                    .child(
                        div()
                            .id(format!("{ID_PREFIX}.body"))
                            .flex_1()
                            .overflow_y_scroll()
                            .track_scroll(&self.body_scroll)
                            .child(section),
                    )
                    .child(footer)
            })
            .child(self.announcer.view());
        self.focus
            .install(root, |view: &mut Self| &mut view.focus, cx)
    }
}
