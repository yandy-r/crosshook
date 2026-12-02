//! What one frame of the wizard modal draws, copied out of the view so the drawing code can hold
//! `&mut App`.

use crosshook_view_model::onboarding::{
    all_satisfied, first_missing, last_checked_text, required_fields, run_checks_label,
    OnboardingStage,
};
use crosshook_view_model::profile::editor::LoadState;
use gpui::{App, Entity, ScrollHandle};

use super::footer::{self, Primary};
use super::review::Data;
use super::OnboardingWizardView;
use crate::screens::profiles::editor::ProfileEditorView;

/// An owned copy of what one frame draws.
pub(super) struct Frame {
    pub(super) stage: OnboardingStage,
    pub(super) eyebrow: String,
    pub(super) title: &'static str,
    pub(super) banner: Option<String>,
    pub(super) skip_enabled: bool,
    pub(super) footer: footer::State,
    pub(super) review: Option<Data>,
    pub(super) editor: Entity<ProfileEditorView>,
    pub(super) scroll: ScrollHandle,
    pub(super) steam_hint: bool,
    /// This frame is the first to draw the stage's controls after the modal opened.
    pub(super) landing: bool,
}

impl OnboardingWizardView {
    pub(super) fn frame(&self, cx: &App) -> Frame {
        let model = self.model(cx);
        let method = model.method();
        let stage = self.vm.stage();
        let fields = required_fields(model.draft(), method);
        let readiness = self.vm.readiness();
        let primary = if stage == OnboardingStage::Review {
            Primary::Save {
                enabled: self.vm.save_enabled(all_satisfied(&fields)),
                label: self.vm.save_label(),
                missing: first_missing(&fields)
                    .and_then(|id| fields.iter().find(|field| field.id == id).map(|f| f.label)),
            }
        } else {
            Primary::Next
        };
        // The editor draws its own form error on the editing stages; do not say it twice.
        let editor_error = model.form_error().map(|error| error.message.as_str());
        let banner = self
            .vm
            .banner()
            .filter(|text| !(stage.editor_section().is_some() && Some(*text) == editor_error))
            .map(str::to_owned);
        let locked = stage.editor_section().is_some()
            && !(model.is_open() && model.load_state() == &LoadState::Ready);
        let footer = footer::State {
            locked,
            can_back: self.vm.can_go_back(),
            running: readiness.is_running,
            run_checks_label: run_checks_label(readiness.is_running),
            last_checked: readiness
                .last_checked
                .filter(|_| !readiness.is_running)
                .map(last_checked_text),
            primary,
        };
        let review = (stage == OnboardingStage::Review)
            .then(|| Data::new(fields, &readiness, self.expanded_tool.as_deref()));
        Frame {
            stage,
            eyebrow: self.vm.eyebrow(method),
            title: self.vm.title(),
            banner,
            skip_enabled: !self.vm.is_saving() && !locked,
            landing: !locked && self.landing_pending,
            footer,
            review,
            editor: self.editor.clone(),
            scroll: self.scroll.clone(),
            steam_hint: self.steam_deck && stage.editor_section().is_some(),
        }
    }
}
