//! The gamescope form, shared by the launch Gamescope sub-tab and (next) the
//! profile editor's Trainer gamescope panel (Classic reuses
//! `GamescopeConfigPanel` for both).
//!
//! - [`GamescopeFormState`] is what an owner keeps between frames: the select
//!   and text input states, and what the user last typed into each text
//!   field ([`TypedTexts`]). [`GamescopeFormState::edit`] turns a control's
//!   [`GamescopeEdit`] into the owner's next record with Classic's rules and
//!   the typed-text bookkeeping.
//! - [`GamescopeForm`] is one frame's plain data and callbacks; its `build`
//!   draws the form ([`view`]). It never calls the app: the owner saves.
//!
//! Every focus id and selector starts with the owner's prefix, so two forms
//! can share a window.

mod view;

use std::rc::Rc;

use crosshook_view_model::launch::options::gamescope::GamescopeNumber;
use crosshook_view_model::launch::options::{
    CapabilityGate, GamescopeEdit, GamescopeRecord, GamescopeText, ResolutionTarget, TypedTexts,
};
use crosshook_widgets::form::{SelectState, TextInputState};
use gpui::{App, AppContext as _, Entity, SharedString, Window};

/// Every text field, in drawing order.
const TEXT_FIELDS: [GamescopeText; 7] = [
    GamescopeText::Number(GamescopeNumber::InternalWidth),
    GamescopeText::Number(GamescopeNumber::InternalHeight),
    GamescopeText::Number(GamescopeNumber::OutputWidth),
    GamescopeText::Number(GamescopeNumber::OutputHeight),
    GamescopeText::Number(GamescopeNumber::FrameRateLimit),
    GamescopeText::Number(GamescopeNumber::FsrSharpness),
    GamescopeText::ExtraArgs,
];

/// What an owner keeps for its gamescope form between frames.
#[derive(Default)]
pub struct GamescopeFormState {
    controls: Option<GamescopeControls>,
    typed: TypedTexts<GamescopeText, GamescopeRecord>,
}

/// The form's control states, created on the first draw.
#[derive(Clone)]
pub struct GamescopeControls {
    internal_preset: Entity<SelectState>,
    output_preset: Entity<SelectState>,
    filter: Entity<SelectState>,
    inputs: Vec<(GamescopeText, Entity<TextInputState>)>,
}

impl GamescopeControls {
    fn preset(&self, target: ResolutionTarget) -> &Entity<SelectState> {
        match target {
            ResolutionTarget::Internal => &self.internal_preset,
            ResolutionTarget::Output => &self.output_preset,
        }
    }

    fn input(&self, field: GamescopeText) -> &Entity<TextInputState> {
        self.inputs
            .iter()
            .find(|(key, _)| *key == field)
            .map(|(_, input)| input)
            .expect("every text field has an input")
    }
}

/// Each text field's text and error for one frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GamescopeTexts(Vec<(GamescopeText, String, Option<&'static str>)>);

impl GamescopeTexts {
    /// `field`'s text and error.
    pub fn get(&self, field: GamescopeText) -> (String, Option<&'static str>) {
        self.0
            .iter()
            .find(|(key, ..)| *key == field)
            .map(|(_, text, error)| (text.clone(), *error))
            .unwrap_or_default()
    }
}

impl GamescopeFormState {
    /// The control states, created on first use.
    pub fn controls(&mut self, window: &mut Window, cx: &mut App) -> GamescopeControls {
        self.controls
            .get_or_insert_with(|| GamescopeControls {
                internal_preset: cx.new(|_| SelectState::new()),
                output_preset: cx.new(|_| SelectState::new()),
                filter: cx.new(|_| SelectState::new()),
                inputs: TEXT_FIELDS
                    .into_iter()
                    .map(|field| (field, cx.new(|cx| TextInputState::new(window, cx))))
                    .collect(),
            })
            .clone()
    }

    /// Each text field's text: what was typed while `draft` is unchanged
    /// since, else the record's own.
    pub fn texts(&self, draft: Option<&GamescopeRecord>) -> GamescopeTexts {
        GamescopeTexts(
            TEXT_FIELDS
                .into_iter()
                .map(|field| {
                    let (text, error) = self.typed.field(field, draft, || {
                        draft.map(|record| record.text(field)).unwrap_or_default()
                    });
                    (field, text, error)
                })
                .collect(),
        )
    }

    /// `field`'s text and error (see [`Self::texts`]).
    pub fn text(
        &self,
        field: GamescopeText,
        draft: Option<&GamescopeRecord>,
    ) -> (String, Option<&'static str>) {
        self.texts(draft).get(field)
    }

    /// Applies a control's `edit` to the owner's `draft`. `commit` gets the
    /// next record when the control takes the edit and it parses, and
    /// answers the draft as it is afterwards; a text edit is then remembered
    /// with its error, so an invalid number shows inline and nothing is
    /// saved. Returns whether anything changed for the view.
    pub fn edit(
        &mut self,
        draft: Option<&GamescopeRecord>,
        gate: &CapabilityGate,
        edit: GamescopeEdit,
        commit: impl FnOnce(GamescopeRecord) -> Option<GamescopeRecord>,
    ) -> bool {
        let Some(draft) = draft.filter(|draft| draft.accepts(&edit, gate)) else {
            return false;
        };
        let result = draft.apply(&edit);
        let after = match &result {
            Ok(next) => commit(next.clone()),
            Err(_) => Some(draft.clone()),
        };
        if let GamescopeEdit::Text(field, text) = edit {
            self.typed.typed(field, text, result.err(), after);
        } else {
            self.typed.retain_current(after.as_ref());
        }
        true
    }

    /// Forgets every typed text (another profile is shown).
    pub fn clear_typed(&mut self) {
        self.typed.clear();
    }
}

/// One frame of the gamescope form: plain data and the owner's callbacks.
pub struct GamescopeForm {
    /// Focus id and selector prefix (`launch.options.gamescope`).
    pub prefix: SharedString,
    /// The record the controls show (the owner's draft).
    pub record: GamescopeRecord,
    /// The text fields' text and errors ([`GamescopeFormState::texts`]).
    pub texts: GamescopeTexts,
    /// The `gamescope` capability's gate.
    pub gate: CapabilityGate,
    /// Inside a gamescope session (the platform facts, never probed here).
    pub inside_session: bool,
    /// Whether the body takes edits (loaded, no switch waiting, on and available).
    pub body_editable: bool,
    /// A hint under the enable checkbox (the trainer's `enableHint`).
    pub enable_hint: Option<SharedString>,
    /// A note above the settings while the config shown is derived (the
    /// trainer's `derivedConfigNotice`).
    pub derived_notice: Option<SharedString>,
    /// The control states ([`GamescopeFormState::controls`]).
    pub controls: GamescopeControls,
    /// A control asked for `edit`.
    pub on_edit: Rc<dyn Fn(GamescopeEdit, &mut App)>,
    /// "Copy install command".
    pub on_copy_install: Rc<dyn Fn(&mut App)>,
    /// "Open docs"; `None` hides the action.
    pub on_open_docs: Option<Rc<dyn Fn(&mut App)>>,
}
