//! The onboarding wizard (YAN-870, M3-07): a modal of up to five stages that creates a first
//! profile, with readiness checks on the review stage.
//!
//! Parity oracle: Classic `OnboardingWizard.tsx`, `components/onboarding/*`,
//! `components/wizard/*` and `components/ReadinessChecklist.tsx`.
//!
//! State lives in `crosshook_view_model::onboarding::OnboardingWizard` (stage, readiness result,
//! banners, the save flow); the draft being edited lives in a [`ProfileEditorView`] the wizard
//! owns, opened on a new profile. The four editing stages draw the editor's own sections
//! ([`ProfileEditorView::build_section`]), so they are not a second copy of the form; the
//! review stage is [`review`] and [`checklist`]. Nothing is saved until Save Profile.
//!
//! [`OnboardingWizardView::open`] opens one modal that re-reads this entity every frame (the gate
//! modal's pattern). The shell opens it (`shell::view::onboarding`): once at start when
//! [`OnboardingHost::first_run`] says setup is due, from Library "Add game" and from Settings
//! > General "Run setup wizard".
//!
//! # Effects
//!
//! Service effects (the cached snapshot, the probe, `dismiss_onboarding`) run through the host's
//! [`EffectRunner`]. `SaveDraft` and `Close` are the screen's own: saving sends the editor its
//! Save intent (the editor saves through its runner, so through `ProfileWriter`) and answers the
//! wizard once the editor settles; closing closes the modal and calls the opener. A close the
//! wizard did not make (the overlay stack closed under it) is caught by the modal's `on_dismiss`
//! hook: the wizard resets (`OnboardingIntent::Abandon`) and calls the opener with `None`, once.
//! That close cannot cancel a write already running, so [`OnboardingWizardView::open`] refuses
//! to open again until the editor has finished it.
//!
//! The profile names behind the duplicate-name guard are read again on every open (the editor's
//! `RefreshContext`). The editor runner should be built with
//! `ProfileEditorEffects::creating_runner`, whose writer refuses a name that appeared after
//! that read instead of replacing the profile.
//!
//! # Escape and gamepad B
//!
//! The modal takes them itself (`ModalSpec::on_dismiss_request`): on the first stage they skip
//! setup, asking first when something was typed; on later stages they go back. The Skip Setup
//! button asks the same way on every stage. A backdrop click does nothing (the policy is Escape
//! only), as in Classic. While a save or a dismissal is running, Escape, B and Skip Setup do
//! nothing (Skip Setup is disabled): the modal stays open until it ends.
//!
//! # Focus
//!
//! The editor's controls are page controls. Drawn through
//! `FocusLayer::with_modal_scope` they register in the modal's scope, so they are reachable
//! under the modal's focus trap. The body scrolls inside the modal, with its own scroll handle,
//! so keyboard focus reveals a control below the fold. Every frame, on every stage, the modal
//! drains the editor's signals (announcements, focus requests): a request for a field on
//! another stage, like a missing required row on the Review stage, moves the wizard to that
//! stage and asks the layer to focus the field once it is drawn.
//!
//! LB/RB (F6 / Shift+F6) cycles the modal's declared sections — header (Skip Setup), body
//! (the stage), footer — through the focus layer's one `cycle_zone` move (YAN-2820); focus
//! never leaves the trap, and the controller legend keeps the bumpers while the wizard is open.
//!
//! Storage: runtime-only. `onboarding_completed` is written by the bridge's effect, the profile
//! by the editor's save.

mod actions;
mod buttons;
mod checklist;
mod display;
mod footer;
mod frame;
mod guidance;
mod handoff;
mod modal;
mod nags;
mod review;
#[cfg(all(test, feature = "test-support"))]
mod tests;

pub use handoff::{OpenHostTools, OPEN_HOST_TOOLS, OPEN_HOST_TOOLS_LABEL};

use std::rc::Rc;

use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::onboarding::{
    apply_seed, summary_line, OnboardingEffect, OnboardingIntent, OnboardingWizard,
    ProfileCreateSeed,
};
use crosshook_view_model::profile::editor::{
    LoadState, OpenTarget, ProfileDraft, ProfileField, ALL_FIELDS,
};
use crosshook_view_model::{ServiceError, ServiceErrorKind, ViewModel as _};
use crosshook_widgets::overlay::{ModalId, Overlays};
use gpui::{
    AnyWindowHandle, App, AppContext as _, Context, Entity, ScrollHandle, Subscription, Window,
};

use crate::bridge::{
    call, stall, EffectRunner, LocalFuture, ProfileEditorIntent, ProfileEditorModel,
    ProfileEditorRuntime,
};
use crate::platform::clipboard::Clipboard;
use crate::platform::links::ExternalLinks;
use crate::screens::profiles::editor::ProfileEditorView;
use display::ReadinessDisplay;

/// The modal's accessible name.
pub const MODAL_LABEL: &str = "Setup wizard";
/// Shown under the editing stages on a Steam Deck, where no keyboard is attached.
pub const STEAM_KEYBOARD_HINT: &str = "In Game Mode, press Steam+X to open the on-screen keyboard.";

/// Announced when a probe ends without a result.
pub const CHECKS_FAILED_ANNOUNCEMENT: &str = "System checks could not run.";

/// Whether `intent` changes what the readiness section shows (the probe's state or snapshot).
fn changes_readiness(intent: &OnboardingIntent) -> bool {
    matches!(
        intent,
        OnboardingIntent::Open { .. }
            | OnboardingIntent::Abandon
            | OnboardingIntent::RunChecks
            | OnboardingIntent::CachedLoaded { .. }
            | OnboardingIntent::ChecksFinished { .. }
    )
}

/// Runs when the wizard closes: the saved profile's name, or `None` when setup was skipped.
type CloseFn = Rc<dyn Fn(Option<String>, &mut gpui::Window, &mut App)>;

/// Whether the first-run wizard is due: the startup report's `show && !has_profiles`. A failed
/// read answers `false`, like Classic's unavailable report.
pub type FirstRunFn = Rc<dyn Fn() -> LocalFuture<bool>>;

/// What the wizard needs from outside the view.
#[derive(Clone)]
pub struct OnboardingHost {
    /// Runs the wizard's service effects (the bridge's `OnboardingEffects` in production).
    pub runner: Rc<dyn EffectRunner<OnboardingWizard>>,
    /// Runs the embedded profile editor's effects.
    pub editor_runner: Rc<dyn ProfileEditorRuntime>,
    /// Copy command writes here.
    pub clipboard: Rc<dyn Clipboard>,
    /// Open docs goes through this.
    pub links: Rc<dyn ExternalLinks>,
    /// The controller session is a Steam Deck: show the on-screen keyboard hint.
    pub steam_deck: bool,
    /// Read once by the shell when it mounts, to open the wizard on a fresh install. `None`
    /// (tests of the wizard alone, hosts without a startup report) never opens it by itself.
    pub first_run: Option<FirstRunFn>,
}

/// The wizard: its view-model, the profile editor holding the draft, and the open modal.
pub struct OnboardingWizardView {
    vm: OnboardingWizard,
    runner: Rc<dyn EffectRunner<OnboardingWizard>>,
    editor: Entity<ProfileEditorView>,
    clipboard: Rc<dyn Clipboard>,
    links: Rc<dyn ExternalLinks>,
    steam_deck: bool,
    overlays: Option<Overlays>,
    window: Option<AnyWindowHandle>,
    on_close: Option<CloseFn>,
    modal: Option<ModalId>,
    scroll: ScrollHandle,
    /// The draft as the opening left it (blank, or the seed applied): `Some` once the editor
    /// loaded the new profile and the seed went in. The draft counts as typed-in when it
    /// differs.
    baseline: Option<ProfileDraft>,
    /// The profile name last reported to the view-model (`NameEdited`).
    last_name: String,
    /// `SaveDraft` was sent to the editor and its outcome is not reported yet.
    save_pending: bool,
    /// The draft a failed save left the banner for: once the draft differs, the banner no
    /// longer describes it and the view-model clears it (`OnboardingIntent::DraftEdited`).
    error_draft: Option<ProfileDraft>,
    /// The tool whose Install help is open: the row's index and the tool's id (an index alone
    /// would point at another tool once the list changes).
    expanded_tool: Option<(usize, String)>,
    /// The review stage's readiness display, built when the readiness view changes
    /// ([`Self::refresh_display`]) and shared with the modal.
    display: Rc<ReadinessDisplay>,
    /// A field to focus once drawn, which the modal's next frame hands to the focus layer.
    wanted_focus: Option<ProfileField>,
    /// The modal opened and has not drawn the editor's form yet (see `modal::land_on_first_field`).
    landing_pending: bool,
    /// The shell's nag board, which the Review stage's reminders follow ([`nags`]).
    nags: Option<Entity<crate::screens::nag_board::NagBoard>>,
    _nags: Option<Subscription>,
    /// The way to the Host Tools page, when the shell gave one ([`handoff`]).
    host_tools: Option<handoff::OpenHostTools>,
    _editor: Subscription,
}

impl OnboardingWizardView {
    /// Builds the wizard and its editor. Nothing opens until [`Self::open`].
    pub fn new(host: OnboardingHost, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let editor = cx.new(|cx| ProfileEditorView::new(host.editor_runner, window, cx));
        let subscription = cx.observe(&editor, |wizard, _, cx| wizard.editor_changed(cx));
        Self {
            vm: OnboardingWizard::default(),
            runner: host.runner,
            editor,
            clipboard: host.clipboard,
            links: host.links,
            steam_deck: host.steam_deck,
            overlays: None,
            window: None,
            on_close: None,
            modal: None,
            scroll: ScrollHandle::new(),
            baseline: None,
            last_name: String::new(),
            save_pending: false,
            error_draft: None,
            expanded_tool: None,
            display: Rc::default(),
            wanted_focus: None,
            landing_pending: false,
            nags: None,
            _nags: None,
            host_tools: None,
            _editor: subscription,
        }
    }

    /// Opens the wizard on a blank profile, seeded when `seed` is given, and calls `on_close`
    /// with the saved profile's name (`None` when skipped) once it closes. Returns `false`,
    /// opening nothing, when the wizard is already open, the overlay stack is full, or the
    /// editor is still finishing a save from an earlier opening (a modal closed under the wizard
    /// mid-save cannot cancel the write; the caller may try again once it ends).
    pub fn open(
        &mut self,
        overlays: &Overlays,
        seed: Option<ProfileCreateSeed>,
        on_close: impl Fn(Option<String>, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.modal.is_some() || self.model(cx).is_saving() {
            return false;
        }
        let wizard = cx.entity();
        let Some(modal) = modal::open(&wizard, overlays, cx) else {
            return false;
        };
        self.modal = Some(modal);
        self.overlays = Some(overlays.clone());
        self.window = Some(window.window_handle());
        self.on_close = Some(Rc::new(on_close));
        self.baseline = None;
        self.last_name.clear();
        self.save_pending = false;
        self.error_draft = None;
        self.expanded_tool = None;
        self.wanted_focus = None;
        self.landing_pending = true;
        self.scroll
            .set_offset(gpui::point(gpui::px(0.), gpui::px(0.)));
        self.editor.update(cx, |editor, cx| {
            editor.set_overlays(overlays.clone());
            editor.open(OpenTarget::New, cx);
            // The profile names the duplicate-name guard reads were loaded once with the
            // editor's context; profiles written since (by an earlier run of this wizard, on
            // the Profiles screen, by an import) are in the refreshed list.
            editor.send(ProfileEditorIntent::RefreshContext, cx);
        });
        self.send(OnboardingIntent::Open { seed }, cx);
        true
    }

    /// Whether the wizard's modal is open.
    pub fn is_open(&self) -> bool {
        self.modal.is_some()
    }

    /// Reduces `intent` and runs its effects: the screen's own here, the services through the
    /// runner with the answer fed back.
    pub fn send(&mut self, intent: OnboardingIntent, cx: &mut Context<Self>) {
        let stage = self.vm.stage();
        let readiness_changes = changes_readiness(&intent);
        let probe_answer = matches!(intent, OnboardingIntent::ChecksFinished { .. });
        let was_running = self.vm.readiness().is_running;
        let effects = stall::time_update(std::any::type_name::<OnboardingWizard>(), || {
            self.vm.reduce(intent)
        });
        if readiness_changes {
            self.refresh_display();
        }
        if probe_answer && was_running && !self.vm.readiness().is_running {
            self.announce_checks_finished(cx);
        }
        if self.vm.stage() != stage {
            self.stage_changed(cx);
        }
        self.repaint(cx);
        for effect in effects {
            match effect {
                OnboardingEffect::SaveDraft { .. } => self.save_draft(cx),
                OnboardingEffect::Close { created } => self.close(created, cx),
                effect => {
                    let work = self.runner.run(effect);
                    call(cx, work, |wizard, answer, cx| {
                        if let Some(intent) = answer {
                            wizard.send(intent, cx);
                        }
                    })
                    .detach();
                }
            }
        }
    }

    /// Rebuilds the review stage's display model from the view-model's readiness.
    fn refresh_display(&mut self) {
        self.display = Rc::new(ReadinessDisplay::new(&self.vm.readiness()));
    }

    /// Tells a screen reader a probe ended: how it went, politely.
    fn announce_checks_finished(&self, cx: &mut Context<Self>) {
        let readiness = self.vm.readiness();
        let message = match (readiness.error, readiness.snapshot) {
            (Some(_), _) => CHECKS_FAILED_ANNOUNCEMENT.to_owned(),
            (None, Some(snapshot)) => format!("System checks finished. {}", summary_line(snapshot)),
            (None, None) => "System checks finished.".to_owned(),
        };
        let announcer = self.editor.read(cx).announcer().clone();
        announcer.polite(&message, cx);
    }

    /// The editor's current runner method (a native launch skips the trainer).
    fn method(&self, cx: &App) -> LaunchMethod {
        self.model(cx).method()
    }

    fn model<'a>(&self, cx: &'a App) -> &'a ProfileEditorModel {
        self.editor.read(cx).editor()
    }

    /// Whether the draft holds anything the opening did not put there.
    fn has_input(&self, cx: &App) -> bool {
        let model = self.model(cx);
        match &self.baseline {
            Some(baseline) => model.draft() != baseline,
            None => model.is_dirty(),
        }
    }

    /// Redraws the modal, which the host's root draws: the wizard cannot rely on the host
    /// observing it.
    fn repaint(&self, cx: &mut Context<Self>) {
        cx.notify();
        if let (Some(_), Some(window)) = (self.modal, self.window) {
            cx.defer(move |cx| {
                window.update(cx, |_, window, _| window.refresh()).ok();
            });
        }
    }

    fn stage_changed(&mut self, cx: &mut Context<Self>) {
        self.scroll
            .set_offset(gpui::point(gpui::px(0.), gpui::px(0.)));
        let method = self.method(cx);
        let message = format!("{}: {}", self.vm.eyebrow(method), self.vm.title());
        let announcer = self.editor.read(cx).announcer().clone();
        announcer.polite(&message, cx);
    }

    /// Runs after every editor update: seeds the draft once the new profile loaded, tells the
    /// view-model when the name changed, and reports a finished save.
    fn editor_changed(&mut self, cx: &mut Context<Self>) {
        if self.modal.is_some() {
            self.prepare_draft(cx);
            let name = self.model(cx).draft().identity.name.clone();
            if name != self.last_name {
                self.last_name = name;
                self.send(OnboardingIntent::NameEdited, cx);
            }
            self.clear_stale_save_error(cx);
            self.settle_save(cx);
        }
        self.repaint(cx);
    }

    /// Drops the save-error banner once the draft is no longer the one the save failed on.
    fn clear_stale_save_error(&mut self, cx: &mut Context<Self>) {
        let edited = self
            .error_draft
            .as_ref()
            .is_some_and(|failed| failed != self.model(cx).draft());
        if edited {
            self.error_draft = None;
            self.send(OnboardingIntent::DraftEdited, cx);
        }
    }

    /// Once the editor holds the new blank profile: applies the seed through the editor's own
    /// edit intents, then records the result as the baseline for "typed anything".
    fn prepare_draft(&mut self, cx: &mut Context<Self>) {
        let model = self.model(cx);
        let loaded = model.is_open()
            && model.load_state() == &LoadState::Ready
            && model.saved_name().is_none();
        if self.baseline.is_some() || !loaded {
            return;
        }
        let current = model.draft().clone();
        let mut seeded = current.clone();
        if let Some(seed) = self.vm.seed() {
            apply_seed(&mut seeded, seed);
        }
        let edits: Vec<(ProfileField, String)> = ALL_FIELDS
            .iter()
            .copied()
            .filter(|field| field.is_text())
            .filter_map(|field| {
                let value = seeded.text(field)?;
                (current.text(field) != Some(value)).then(|| (field, value.to_owned()))
            })
            .collect();
        self.editor.update(cx, |editor, cx| {
            for (field, value) in edits {
                editor.send(ProfileEditorIntent::SetText { field, value }, cx);
            }
        });
        // What the editor holds after the edits (it may derive fields from them), not what the
        // seed alone would give.
        self.baseline = Some(self.model(cx).draft().clone());
    }

    /// Asks the editor to save its draft; the outcome is reported by [`Self::settle_save`].
    fn save_draft(&mut self, cx: &mut Context<Self>) {
        self.save_pending = true;
        self.error_draft = None;
        self.editor
            .update(cx, |editor, cx| editor.send(ProfileEditorIntent::Save, cx));
        self.settle_save(cx);
    }

    /// Reports the editor's save to the view-model once it is no longer in flight, exactly once.
    fn settle_save(&mut self, cx: &mut Context<Self>) {
        if !self.save_pending {
            return;
        }
        let model = self.model(cx);
        if model.is_saving() {
            return;
        }
        let result = match model.saved_name() {
            Some(name) => Ok(name.to_owned()),
            None => Err(ServiceError::new(
                ServiceErrorKind::Internal,
                save_error(model),
            )),
        };
        let failed_draft = result.is_err().then(|| model.draft().clone());
        self.save_pending = false;
        self.error_draft = failed_draft;
        self.send(OnboardingIntent::SaveFinished(result), cx);
    }

    /// Closes the modal and tells the opener. Calling it again, or after the modal closed some
    /// other way, does nothing.
    fn close(&mut self, created: Option<String>, cx: &mut Context<Self>) {
        let (modal, overlays) = (self.modal.take(), self.overlays.clone());
        if let (Some(id), Some(overlays)) = (modal, overlays) {
            overlays.close(id, cx);
        }
        self.tell_opener(created, cx);
    }

    /// The modal closed by a path other than [`Self::close`] (the overlay stack was closed
    /// under the wizard): resets the wizard and tells the opener the setup was skipped, once.
    /// The close `close` itself causes arrives here too, with the modal already forgotten.
    pub(super) fn modal_closed(&mut self, id: ModalId, cx: &mut Context<Self>) {
        if self.modal != Some(id) {
            return;
        }
        self.modal = None;
        self.save_pending = false;
        self.error_draft = None;
        self.send(OnboardingIntent::Abandon, cx);
        self.tell_opener(None, cx);
    }

    /// Calls the opener's callback once (deferred: the opener may update the shell).
    fn tell_opener(&mut self, created: Option<String>, cx: &mut Context<Self>) {
        let (on_close, window) = (self.on_close.take(), self.window.take());
        if let (Some(on_close), Some(window)) = (on_close, window) {
            cx.defer(move |cx| {
                window
                    .update(cx, |_, window, cx| on_close(created, window, cx))
                    .ok();
            });
        }
    }
}

/// Why the editor did not save: its form error, else the first field error as `Label: message`
/// (the editor's messages are path-free). Empty when it gave none; the view-model then shows its
/// own fixed text.
fn save_error(model: &ProfileEditorModel) -> String {
    if let Some(error) = model.form_error() {
        return error.message.clone();
    }
    ALL_FIELDS
        .iter()
        .find_map(|field| {
            model
                .form()
                .error(*field)
                .map(|message| format!("{}: {message}", field.label()))
        })
        .unwrap_or_default()
}
