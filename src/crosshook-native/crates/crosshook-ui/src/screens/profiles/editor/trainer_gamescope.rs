//! The Trainer gamescope panel (`launch.trainer_gamescope`): the shared
//! [`GamescopeForm`] over the config core resolves for the trainer, edited
//! through the profile draft (so the draft autosave or Save writes it with
//! `ProfileWriter::save`, never a section save).
//!
//! Parity oracle: React `HeroProfileEditorSections.tsx` (section 8),
//! `GamescopeConfigPanel.tsx` and `resolveTrainerGamescopeForDisplay`.
//!
//! - **Shown config.** [`bridge::trainer_gamescope_display`] runs core's
//!   `LaunchSection::resolved_trainer_gamescope` over the draft: the trainer's
//!   own config while on, else a windowed copy of an enabled game config
//!   (with the derived notice), else the defaults.
//! - **Edits** apply to the shown config and the result replaces the
//!   trainer's own config (Classic's `onChange`), so editing a derived
//!   config materializes the override.
//! - **No session warning**: Classic passes `isInsideGamescopeSession={false}`.
//! - **Capabilities** come from the runner's cached readiness snapshot, asked
//!   for once on the first draw (Classic `useCapabilityGate('gamescope')`); a
//!   failed load is asked again on the next draw.

use std::rc::Rc;

use crosshook_view_model::launch::options::gamescope::CAPABILITY_ID;
use crosshook_view_model::launch::options::{CapabilityGate, GamescopeEdit};
use crosshook_view_model::profile::editor::{
    ProfileField, TrainerGamescopeDisplay, TRAINER_GAMESCOPE_ENABLE_HINT,
};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::theme::styles::{self, TextRole};
use crosshook_widgets::theme::Theme;
use gpui::{div, AnyElement, App, Context, IntoElement, ParentElement as _, Styled as _, Window};

use super::{field_focus_id, ProfileEditorView};
use crate::bridge::{self, ProfileEditorIntent};
use crate::platform::clipboard::{Clipboard, SystemClipboard};
use crate::screens::launch::subtabs::capability::{CapabilityActions, HostCapabilities};
use crate::screens::launch::subtabs::gamescope_form::{GamescopeForm, GamescopeFormState};

/// The panel's eyebrow (Classic `DashboardPanelSection eyebrow`).
pub const EYEBROW: &str = "Trainer";
/// The panel's title.
pub const TITLE: &str = "Gamescope";

/// What the editor keeps for its Trainer gamescope panel between frames.
pub(super) struct TrainerGamescopePanel {
    form: GamescopeFormState,
    capabilities: HostCapabilities,
    clipboard: Rc<dyn Clipboard>,
    /// The profile the typed texts belong to.
    profile: Option<String>,
}

impl Default for TrainerGamescopePanel {
    fn default() -> Self {
        Self {
            form: GamescopeFormState::default(),
            capabilities: HostCapabilities::default(),
            clipboard: Rc::new(SystemClipboard),
            profile: None,
        }
    }
}

/// Focus id and selector prefix of the panel's controls
/// (`profile-editor.launch.trainer_gamescope`).
pub fn prefix() -> String {
    field_focus_id(ProfileField::TrainerGamescope)
        .as_str()
        .to_owned()
}

impl ProfileEditorView {
    /// The trainer gamescope config the panel shows now.
    pub fn trainer_gamescope_display(&self) -> TrainerGamescopeDisplay {
        bridge::trainer_gamescope_display(self.editor.draft())
    }

    /// The `gamescope` capability's gate.
    pub fn trainer_gamescope_gate(&self) -> CapabilityGate {
        self.trainer_gamescope.capabilities.gate(CAPABILITY_ID)
    }

    /// Whether the panel's settings take edits: the editor takes edits, the
    /// shown config is on and gamescope is available.
    pub fn trainer_gamescope_editable(&self) -> bool {
        !self.locked
            && self.editor.is_editable(ProfileField::TrainerGamescope)
            && !self
                .trainer_gamescope_display()
                .config
                .body_disabled(&self.trainer_gamescope_gate())
    }

    /// A control of the panel asked for `edit`: the shown config with the
    /// edit replaces the trainer's own in the draft (or the typed text shows
    /// its error), and the draft autosave writes it later.
    pub fn apply_trainer_gamescope(&mut self, edit: GamescopeEdit, cx: &mut Context<Self>) {
        if self.locked || !self.editor.is_editable(ProfileField::TrainerGamescope) {
            return;
        }
        let shown = self.trainer_gamescope_display().config;
        let gate = self.trainer_gamescope_gate();
        let mut form = std::mem::take(&mut self.trainer_gamescope.form);
        let changed = form.edit(Some(&shown), &gate, edit, |next| {
            self.send(ProfileEditorIntent::SetTrainerGamescope(next), cx);
            Some(self.trainer_gamescope_display().config)
        });
        self.trainer_gamescope.form = form;
        if changed {
            cx.notify();
        }
    }

    /// Asks for the capabilities once (again for another profile after a
    /// failure) and forgets typed texts of another profile.
    fn sync_trainer_gamescope(&mut self, cx: &mut Context<Self>) {
        let profile = self.editor.saved_name().map(str::to_owned);
        if self.trainer_gamescope.profile != profile {
            self.trainer_gamescope.form.forget_profile();
            self.trainer_gamescope.capabilities.retry_failed();
            self.trainer_gamescope.profile = profile;
        }
        let runner = self.runner.clone();
        HostCapabilities::ensure_with(
            self,
            |view| &mut view.trainer_gamescope.capabilities,
            || runner.capabilities(),
            cx,
        );
    }

    fn capability_actions(&self) -> CapabilityActions {
        CapabilityActions::new(
            self.trainer_gamescope.clipboard.clone(),
            self.runner.external_links(),
            self.overlays.clone(),
        )
    }

    /// The Trainer gamescope panel: Classic's section header, then the
    /// shared form.
    pub(super) fn trainer_gamescope_panel(
        &mut self,
        theme: &Theme,
        focus: &mut FocusLayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.sync_trainer_gamescope(cx);
        let display = self.trainer_gamescope_display();
        let gate = self.trainer_gamescope_gate();
        let controls = self.trainer_gamescope.form.controls(window, cx);
        let sections = self.trainer_gamescope.form.sections(&display.config);
        let (edit, toggle) = (cx.weak_entity(), cx.weak_entity());
        let (copy, open) = (cx.weak_entity(), cx.weak_entity());
        let form = GamescopeForm {
            prefix: prefix().into(),
            texts: self.trainer_gamescope.form.texts(Some(&display.config)),
            record: display.config,
            gate,
            inside_session: false,
            body_editable: self.trainer_gamescope_editable(),
            enable_hint: Some(TRAINER_GAMESCOPE_ENABLE_HINT.into()),
            derived_notice: self.editor.trainer_gamescope_notice().map(Into::into),
            controls,
            sections,
            on_edit: Rc::new(move |change: GamescopeEdit, cx: &mut App| {
                edit.update(cx, |view, cx| view.apply_trainer_gamescope(change, cx))
                    .ok();
            }),
            on_section: Rc::new(move |section, open, cx: &mut App| {
                toggle
                    .update(cx, |view, cx| {
                        view.trainer_gamescope.form.set_section(section, open);
                        cx.notify();
                    })
                    .ok();
            }),
            on_copy_install: Rc::new(move |cx: &mut App| {
                copy.update(cx, |view, cx| {
                    let gate = view.trainer_gamescope_gate();
                    view.capability_actions().copy_install_command(&gate, cx);
                })
                .ok();
            }),
            on_open_docs: self.capability_actions().can_open_docs().then(|| {
                Rc::new(move |cx: &mut App| {
                    open.update(cx, |view, cx| {
                        let gate = view.trainer_gamescope_gate();
                        view.capability_actions().open_docs(&gate, cx);
                    })
                    .ok();
                }) as Rc<dyn Fn(&mut App)>
            }),
        };
        div()
            .flex()
            .flex_col()
            .gap(theme.spacing(10.0))
            .child(
                styles::text(theme, TextRole::Eyebrow)
                    .apply(div())
                    .child(EYEBROW),
            )
            .child(
                styles::text(theme, TextRole::Heading)
                    .apply(div())
                    .child(TITLE),
            )
            .child(form.build(theme, focus, window, cx))
            .into_any_element()
    }

    /// Replaces the clipboard "Copy install command" writes to (tests).
    #[cfg(feature = "test-support")]
    pub fn set_trainer_gamescope_clipboard(&mut self, clipboard: Rc<dyn Clipboard>) {
        self.trainer_gamescope.clipboard = clipboard;
    }
}
