//! The native profile editor (M2-04): a reusable view over
//! `crosshook_view_model::profile::editor::ProfileEditor`.
//!
//! State lives in the view-model; this view draws it and turns input into
//! intents. Typing updates the form and schedules autosave when enabled.
//! Service calls run through [`ProfileEditorEffects`] on the app
//! runtime, never on the UI thread.
//!
//! The gallery uses the editor as a standalone view. Hero Profiles draws
//! the same form in the shell's focus scope.
//! The YAN-2690 advisory extras (`extras`) draw between the header and the
//! form-error banner, the umu coverage note sits by the Runner select, and
//! the Profile Name and prefix dependency inputs offer text suggestions
//! created once and synced from the view-model (never a service call).
//! The Trainer section draws the full Trainer gamescope panel
//! (`trainer_gamescope`), the shared gamescope form over core's resolved
//! trainer config, saved through the draft.

mod art;
mod autosave_view;
mod backdrop;
mod chip;
mod conflict;
mod controls;
mod extras;
mod media;
mod render;
mod runtime;
mod sections;
mod trainer_gamescope;

#[cfg(all(test, feature = "test-support"))]
mod sim_tests;

use std::collections::HashMap;
use std::rc::Rc;

use crosshook_view_model::profile::autosave::ConflictDetails;
use crosshook_view_model::profile::editor::{
    EditorSignal, LoadState, OpenTarget, ProfileField, ALL_FIELDS,
};
use crosshook_widgets::a11y::Announcer;
use crosshook_widgets::focus::{FocusId, FocusLayer};
use crosshook_widgets::form::{SelectState, Suggestions, TextInputState};
use crosshook_widgets::overlay::Overlays;
use gpui::{AppContext as _, Context, Entity, ScrollHandle, Subscription, Window};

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
    standalone_focus: Option<FocusLayer>,
    editor: ProfileEditorModel,
    #[cfg(feature = "test-support")]
    /// Existing-profile open requests, including autosave reloads (test observation only).
    opened_profiles: Vec<String>,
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
    /// Rows the Profile Name input offers: the existing profile names,
    /// synced from the editor context (no service call).
    name_suggestions: Suggestions,
    /// Rows the prefix dependency input offers: the static known verbs.
    dependency_suggestions: Suggestions,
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
    root_overlays: Option<Overlays>,
    /// The window's overlay host, passed by every real host (owned through
    /// [`Self::host_overlays`] or embedded through [`Self::set_overlays`]);
    /// tooltips open in it.
    overlays: Option<Overlays>,
    /// A control to focus once the open profile is ready and it is enabled
    /// (a host returning focus after its action reloaded the editor).
    focus_when_ready: Option<FocusId>,
    /// A host action (rename, duplicate, delete) is running: edits are
    /// refused.
    locked: bool,
    /// The Trainer gamescope panel's form, capabilities and clipboard.
    trainer_gamescope: trainer_gamescope::TrainerGamescopePanel,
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
        // One `Suggestions` per input, created here and kept: the rows are
        // replaced in place, never rebuilt per frame.
        let name_suggestions = Suggestions::new(window, cx);
        let dependency_suggestions = Suggestions::new(window, cx);
        dependency_suggestions.set(
            ProfileEditorModel::default()
                .prefix_dependency_suggestions()
                .iter()
                .copied(),
            cx,
        );
        let mut view = Self {
            standalone_focus: Some(FocusLayer::new(ID_PREFIX, cx)),
            editor: ProfileEditorModel::default(),
            #[cfg(feature = "test-support")]
            opened_profiles: Vec::new(),
            runner,
            art,
            art_refresh: true,
            art_load_state: LoadState::Empty,
            announcer: Announcer::new(cx),
            texts,
            selects,
            proton_select: cx.new(|_| SelectState::new()),
            dependency_input: cx.new(|cx| TextInputState::new(window, cx)),
            name_suggestions,
            dependency_suggestions,
            body_scroll: ScrollHandle::new(),
            pending_focus: None,
            autosave: None,
            conflict_details: None,
            conflict_summary: Rc::new(std::cell::RefCell::new(conflict::Summary::Loading)),
            save_review: None,
            toolbar: None,
            root_overlays: None,
            overlays: None,
            focus_when_ready: None,
            locked: false,
            trainer_gamescope: trainer_gamescope::TrainerGamescopePanel::default(),
            _subscriptions: subscriptions,
        };
        cx.on_release(ProfileEditorView::release_art).detach();
        view.send(ProfileEditorIntent::Mount, cx);
        view
    }

    /// Opens a saved profile, or a new one.
    pub fn open(&mut self, target: OpenTarget, cx: &mut Context<Self>) {
        #[cfg(feature = "test-support")]
        if let OpenTarget::Existing(name) = &target {
            self.opened_profiles.push(name.clone());
        }
        if let Some(host) = self.autosave.as_mut() {
            host.suspended = false;
        }
        self.send(ProfileEditorIntent::Open(target), cx);
    }

    /// The editor state (tests and hosts read selectors from it).
    pub fn editor(&self) -> &ProfileEditorModel {
        &self.editor
    }

    /// Existing-profile open requests, including autosave reloads (test observation only).
    #[cfg(feature = "test-support")]
    pub fn opened_profiles_for_test(&self) -> &[String] {
        &self.opened_profiles
    }

    /// The live-region announcer the editor speaks through.
    pub fn announcer(&self) -> &Announcer {
        &self.announcer
    }

    /// The editor control holding keyboard focus, if any.
    pub fn focused(&self) -> Option<&FocusId> {
        self.standalone_focus.as_ref()?.zones().focused()
    }

    /// The bounds of the focused control in the last frame.
    pub fn focused_rect(&self) -> Option<crosshook_widgets::focus::Rect> {
        self.standalone_focus.as_ref()?.focused_rect()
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
    /// focus layer and is drawn by it (a standalone workspace window). The
    /// handle is kept for the view's own tooltips (see [`Self::set_overlays`]).
    pub fn host_overlays(
        &mut self,
        overlays: Overlays,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        overlays.attach(window, cx, |view: &mut Self| {
            view.standalone_focus.as_mut().expect("standalone editor")
        });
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
    pub fn is_typing(&self, window: &Window, cx: &gpui::App) -> bool {
        self.texts
            .values()
            .chain([&self.dependency_input])
            .any(|state| state.read(cx).contains_focus(window, cx))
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

    pub(crate) fn apply_pending_focus(
        &mut self,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_actionable() {
            if let Some(id) = self.focus_when_ready.take() {
                if !focus.focus_and_reveal(&id, window, cx) {
                    self.focus_when_ready = Some(id);
                    cx.notify();
                }
            }
        }
        let Some((field, attempts)) = self.pending_focus.take() else {
            return;
        };
        let ok = focus.focus_and_reveal(&field_focus_id(field), window, cx);
        if !ok && attempts > 1 {
            self.pending_focus = Some((field, attempts - 1));
            cx.notify();
        }
    }

    /// Takes the waiting focus request: a host that shows the field on another page (the
    /// onboarding wizard's stages) moves there and focuses it itself, so the editor does not.
    pub(crate) fn take_pending_focus(&mut self) -> Option<ProfileField> {
        self.pending_focus.take().map(|(field, _)| field)
    }

    /// Announces what the last updates asked for and queues focus requests.
    pub(crate) fn apply_signals(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
                    window.defer(cx, |window, cx| {
                        window.dispatch_action(Box::new(crate::shell::actions::OpenSettings), cx);
                    });
                }
            }
        }
    }
}
