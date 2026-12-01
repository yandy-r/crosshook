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

mod art;
mod autosave_view;
mod backdrop;
mod chip;
mod conflict;
mod controls;
mod media;
mod runtime;
mod sections;

#[cfg(all(test, feature = "test-support"))]
mod sim_tests;

use std::collections::HashMap;
use std::rc::Rc;

use crosshook_view_model::profile::autosave::ConflictDetails;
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
    StatefulInteractiveElement as _, Styled as _, Subscription, Window,
};

use crate::bridge::{
    dispatch_observed, ProfileEditorIntent, ProfileEditorModel, ProfileEditorRuntime,
};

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
    runner: Rc<dyn ProfileEditorRuntime>,
    art: Option<art::EditorArt>,
    /// Art inputs may change on load/blur/import/Clear, never per keystroke.
    art_refresh: bool,
    /// Last reduced load state; the next Ready transition refreshes art.
    art_load_state: LoadState,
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
    /// Autosave, once a host turns it on ([`Self::attach_autosave`]).
    autosave: Option<autosave_view::AutosaveHost>,
    /// The open autosave conflict, until the user resolves it.
    conflict_details: Option<ConflictDetails>,
    /// Shared with the conflict dialog, which draws while this view renders.
    conflict_summary: Rc<std::cell::RefCell<conflict::Summary>>,
    /// Asked before a new profile's first save (the overwrite review).
    save_review: Option<SaveReview>,
    /// The host's toolbar, drawn above the header in this view's focus layer
    /// so Tab reaches it and dialogs return focus to it.
    toolbar: Option<Toolbar>,
    /// Overlays this view draws as the root (a standalone workspace).
    root_overlays: Option<crosshook_widgets::overlay::Overlays>,
    /// A control to focus once the open profile is ready and it is enabled
    /// (a host returning focus after its action reloaded the editor).
    focus_when_ready: Option<FocusId>,
    /// A host action (rename, duplicate, delete) is running: edits are
    /// refused.
    locked: bool,
    _subscriptions: Vec<Subscription>,
}

/// Builds the host's toolbar; `actionable` is whether a saved profile is
/// open, ready and not being written.
pub type Toolbar =
    Rc<dyn Fn(bool, &mut FocusLayer, &mut Window, &mut gpui::App) -> gpui::AnyElement>;

/// A new profile is about to be saved: the host may show a review first
/// and calls `proceed` to save.
pub struct SaveReviewRequest {
    /// The trimmed name it will be saved as.
    pub name: String,
    /// The draft's executable path.
    pub executable: String,
    /// The draft's prefix path for the current Runner Method.
    pub prefix: String,
    /// The Runner Method label.
    pub method: &'static str,
    /// Saves the profile.
    pub proceed: Box<dyn FnOnce(&mut gpui::App)>,
}

/// Whether `intent` changes the draft or saves it.
fn is_edit(intent: &ProfileEditorIntent) -> bool {
    use ProfileEditorIntent as I;
    matches!(
        intent,
        I::SetText { .. }
            | I::SetLaunchMethod(_)
            | I::SetUmuPreference(_)
            | I::SetTrainerType(_)
            | I::SetLoadingMode(_)
            | I::SetNetworkIsolation(_)
            | I::SetTrainerGamescope(_)
            | I::ChooseProtonInstall(_)
            | I::AddDependency
            | I::RemoveDependency(_)
            | I::Browse(_)
            | I::ImportArt(_)
            | I::RunAutoPopulate
            | I::ApplyAutoPopulate(_)
            | I::Save
    )
}

/// The host's review hook (see [`ProfileEditorView::set_save_review`]).
pub type SaveReview = Rc<dyn Fn(SaveReviewRequest, &mut gpui::App)>;

/// Frames a focus request may wait for its field to be drawn.
const FOCUS_ATTEMPTS: u8 = 3;

impl ProfileEditorView {
    /// A view running effects through `runner`; loads the editor context.
    pub fn new(
        runner: Rc<dyn ProfileEditorRuntime>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let texts = ALL_FIELDS
            .iter()
            .copied()
            .filter(|field| field.is_text())
            .map(|field| (field, cx.new(|cx| TextInputState::new(window, cx))))
            .collect();
        let art = runner.art_host().map(|host| art::EditorArt::new(host, cx));
        let subscriptions = art
            .as_ref()
            .map(|art| cx.observe(&art.covers, |_, _, cx| cx.notify()))
            .into_iter()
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
            art,
            art_refresh: true,
            art_load_state: LoadState::Empty,
            announcer: Announcer::new(cx),
            texts,
            selects,
            proton_select: cx.new(|_| SelectState::new()),
            dependency_input: cx.new(|cx| TextInputState::new(window, cx)),
            body_scroll: ScrollHandle::new(),
            pending_focus: None,
            autosave: None,
            conflict_details: None,
            conflict_summary: Rc::new(std::cell::RefCell::new(conflict::Summary::Loading)),
            save_review: None,
            toolbar: None,
            root_overlays: None,
            focus_when_ready: None,
            locked: false,
            _subscriptions: subscriptions,
        };
        cx.on_release(ProfileEditorView::release_art).detach();
        view.send(ProfileEditorIntent::Mount, cx);
        view
    }

    /// Opens a saved profile, or a new one.
    pub fn open(&mut self, target: OpenTarget, cx: &mut Context<Self>) {
        if let Some(host) = self.autosave.as_mut() {
            host.suspended = false;
        }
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

    /// Reduces `intent` and runs its effects. With autosave on, Save on a
    /// saved profile writes pending edits through the autosave instead, so
    /// the two never write at once.
    pub fn send(&mut self, intent: ProfileEditorIntent, cx: &mut Context<Self>) {
        self.note_art_intent(&intent);
        if self.locked && is_edit(&intent) {
            cx.notify();
            return;
        }
        if matches!(intent, ProfileEditorIntent::Save) {
            if self.autosave_owns_save() {
                self.flush(cx);
                return;
            }
            if self.editor.saved_name().is_none() && self.editor.can_save() {
                if let Some(review) = self.save_review.clone() {
                    let request = self.review_request(cx);
                    review(request, cx);
                    return;
                }
            }
        }
        self.reduce_and_run(intent, cx);
    }

    /// Refuses edits while `locked` (a host action runs on the profile).
    pub fn set_locked(&mut self, locked: bool, cx: &mut Context<Self>) {
        self.locked = locked;
        cx.notify();
    }

    /// Draws `toolbar` above the header.
    pub fn set_toolbar(&mut self, toolbar: Toolbar) {
        self.toolbar = Some(toolbar);
    }

    /// Makes this view the overlay root: `overlays` follows this view's
    /// focus layer and is drawn by it (a standalone workspace window).
    pub fn host_overlays(
        &mut self,
        overlays: crosshook_widgets::overlay::Overlays,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        overlays.attach(window, cx, |view: &mut Self| &mut view.focus);
        self.root_overlays = Some(overlays.clone());
        self.set_overlays(overlays);
    }

    /// Whether lifecycle actions may run on the open profile: a saved
    /// profile, loaded, with no write running.
    pub fn is_actionable(&self) -> bool {
        self.editor.load_state() == &LoadState::Ready
            && self.editor.saved_name().is_some()
            && !self.editor.is_saving()
            && !self.is_autosaving()
    }

    /// Asks `review` before a new profile's first save; it must call the
    /// request's `proceed` to save.
    pub fn set_save_review(&mut self, review: SaveReview) {
        self.save_review = Some(review);
    }

    fn review_request(&self, cx: &mut Context<Self>) -> SaveReviewRequest {
        let draft = self.editor.draft();
        let prefix = match self.editor.method() {
            crosshook_view_model::launch::LaunchMethod::SteamApplaunch => {
                draft.runtime.steam_compatdata_path.clone()
            }
            _ => draft.runtime.prefix_path.clone(),
        };
        let view = cx.weak_entity();
        let reviewed = draft.identity.name.trim().to_owned();
        SaveReviewRequest {
            name: reviewed.clone(),
            executable: draft.identity.executable_path.clone(),
            prefix,
            method: crosshook_view_model::profile::editor::LAUNCH_METHOD_OPTIONS
                .iter()
                .find(|(method, _)| *method == self.editor.method())
                .map_or("", |(_, label)| label),
            proceed: Box::new(move |cx| {
                view.update(cx, |view, cx| {
                    // The name may have changed while the review ran: save
                    // only under the name that was reviewed, else review
                    // again.
                    if view.editor.draft().identity.name.trim() == reviewed {
                        view.reduce_and_run(ProfileEditorIntent::Save, cx);
                    } else {
                        view.send(ProfileEditorIntent::Save, cx);
                    }
                })
                .ok();
            }),
        }
    }

    /// Whether keyboard focus is in one of the editor's text inputs (F2 and
    /// other shortcuts leave typing alone).
    pub fn is_typing(&self) -> bool {
        let Some(focused) = self.focus.zones().focused() else {
            return false;
        };
        *focused == field_focus_id(ProfileField::PrefixDependencies)
            || ALL_FIELDS
                .iter()
                .any(|&field| field.is_text() && *focused == field_focus_id(field))
    }

    fn reduce_and_run(&mut self, intent: ProfileEditorIntent, cx: &mut Context<Self>) {
        let runner = self.runner.clone();
        dispatch_observed(
            self,
            intent,
            |view| &mut view.editor,
            Self::after_update,
            &runner,
            cx,
        );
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
    /// Focuses `id` once the open profile is ready and the control can take
    /// focus.
    pub fn focus_when_ready(&mut self, id: FocusId, cx: &mut Context<Self>) {
        self.focus_when_ready = Some(id);
        cx.notify();
    }

    fn apply_pending_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_actionable() {
            if let Some(id) = self.focus_when_ready.take() {
                if !self.focus.focus_and_reveal(&id, window, cx) {
                    self.focus_when_ready = Some(id);
                    cx.notify();
                }
            }
        }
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
    fn apply_signals(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
                EditorSignal::ArtChanged => self.invalidate_art(cx),
                EditorSignal::OpenSettings => {
                    window.dispatch_action(Box::new(crate::shell::actions::OpenSettings), cx);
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
        let theme = Theme::global(cx).clone();
        let style = self.backdrop_style(&theme);
        let mut strip = TabStrip::new(format!("{ID_PREFIX}.section"), tabs, self.editor.section())
            .on_select(move |section, window, cx| on_select(*section, window, cx));
        if let Some(style) = style {
            strip = strip.tint(style.accent.to_hsla(), backdrop::active_background(&style));
        }
        let tabs = strip.build(&mut self.focus, window, cx);
        match style {
            Some(style) => self.draw_backdrop(tabs, &theme, style),
            None => tabs,
        }
    }

    fn header(&mut self, theme: &Theme, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let chip = self.chip(theme, window, cx);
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
        self.apply_signals(window, cx);
        self.sync_art(window, cx);
        let theme = Theme::global(cx).clone();
        let actionable = self.is_actionable();
        let toolbar = self
            .toolbar
            .clone()
            .map(|toolbar| toolbar(actionable, &mut self.focus, window, cx));
        let header = self.header(&theme, window, cx);
        let banner = self.banner(&theme);
        let body = if self.editor.is_open() {
            let tabs = self.tabs(window, cx);
            let section = self.section(self.editor.section(), &theme, window, cx);
            let footer = self.footer(&theme, window, cx);
            Some((tabs, section, footer))
        } else {
            None
        };
        let mut root = div()
            .size_full()
            .flex()
            .flex_col()
            .gap(theme.spacing(16.0))
            .p(theme.spacing(24.0))
            .bg(theme.color(ColorToken::Bg))
            .text_color(theme.color(ColorToken::Text))
            .children(toolbar)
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
        if let Some(overlays) = self.root_overlays.clone() {
            if let Some(layer) = overlays.render(&mut self.focus, window, cx) {
                root = root.child(layer);
            }
            root = overlays.install(root, cx);
        }
        self.focus
            .install(root, |view: &mut Self| &mut view.focus, cx)
    }
}
