//! The Trainer tab's autosave wiring: edits feed the shared
//! [`SectionAutosave`] runner, writes go through `ProfileWriter` with the
//! revision check, and the chip reports the outcome.

use std::rc::Rc;

use crate::bridge::{
    call, trainer_draft_revision, TrainerLoad, TrainerSaveJob, TrainerSaveOutcome,
};
use crate::screens::profiles::section_autosave::{
    SectionAutosave, SectionAutosaveHost, SectionSave,
};
use crosshook_view_model::hero::TrainerDraft;
use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::profile::autosave::{AutosaveSection, SaveId};
use crosshook_widgets::theme::styles::Tone;
use gpui::Context;

use super::TrainerTab;

impl TrainerTab {
    /// Records a trainer edit and feeds the autosave machine.
    pub(super) fn edited(&mut self, cx: &mut Context<Self>) {
        let (Some(base), Some(draft), Some(_)) = (&self.base, &self.draft, &self.profile) else {
            return;
        };
        if self.seen_draft.as_ref() == Some(draft) {
            return;
        }
        let revision = trainer_draft_revision(base, draft);
        self.seen_draft = Some(draft.clone());
        self.section_edited(AutosaveSection::Trainer, revision, cx);
    }

    /// Adopts a committed write's re-read base; edits made during the write stay
    /// dirty against it through their own revision.
    fn adopt_committed(&mut self, load: TrainerLoad, written: TrainerDraft) {
        self.base = Some(load.base);
        if Some(&written) == self.draft.as_ref() {
            self.draft = Some(load.draft);
            self.seen_draft = self.draft.clone();
        }
    }

    /// Reports a write's outcome to the autosave.
    fn finish_save(
        &mut self,
        id: SaveId,
        written: TrainerDraft,
        outcome: TrainerSaveOutcome,
        cx: &mut Context<Self>,
    ) {
        match outcome {
            TrainerSaveOutcome::Committed { loaded, revision } => self.section_committed(
                id,
                revision,
                |tab, _| tab.adopt_committed(*loaded, written),
                cx,
            ),
            TrainerSaveOutcome::ChangedOnDisk { revision } => {
                self.section_changed_on_disk(id, revision, cx);
            }
            TrainerSaveOutcome::Failed(error) => self.section_failed(id, error, cx),
        }
    }

    /// Flushes, then runs `then` once the writes settle (committed or
    /// definitively failed). Runs at once when nothing is pending. The
    /// window close guard waits on this so quitting cannot cancel a save.
    pub fn settle_then(&mut self, then: Rc<dyn Fn(bool, &mut gpui::App)>, cx: &mut Context<Self>) {
        self.section_settle_then(then, cx);
    }

    /// Writes pending edits now (profile switch, window close).
    pub fn flush(&mut self, cx: &mut Context<Self>) {
        self.section_flush(cx);
    }

    /// Drops the draft and stops queued autosaves before the window closes.
    pub fn discard_for_close(&mut self, cx: &mut Context<Self>) {
        self.section_discard(cx);
        self.pending_switch = None;
        self.load_generation += 1;
        self.load_snapshot = None;
        self.port = None;
        self.draft = None;
        self.seen_draft = None;
        cx.notify();
    }

    /// The chip's Retry.
    pub fn retry(&mut self, cx: &mut Context<Self>) {
        self.section_retry(cx);
    }

    /// Resolves the open conflict.
    pub fn resolve_conflict(&mut self, keep_mine: bool, cx: &mut Context<Self>) {
        self.section_resolve(keep_mine, cx);
    }

    /// The autosave chip text and tone (trainer labels).
    pub(super) fn chip(&self) -> (Tone, String, Option<String>) {
        use crosshook_view_model::profile::autosave::AutosaveTone as T;
        let status = self.autosave.status();
        match status.tone {
            T::Saving => (Tone::Accent, "Saving trainer settings...".into(), None),
            T::Success => (Tone::Success, "Trainer settings saved".into(), None),
            T::Error => (
                Tone::Danger,
                "Trainer settings failed to save".into(),
                status.detail.clone(),
            ),
            T::Warning => (
                Tone::Warning,
                status.label.to_owned(),
                status.detail.clone(),
            ),
            T::Idle => (Tone::Neutral, "Trainer settings saved".into(), None),
        }
    }
}

impl SectionAutosaveHost for TrainerTab {
    fn autosave(&mut self) -> &mut SectionAutosave {
        &mut self.autosave
    }

    fn autosave_profile(&self) -> Option<&str> {
        self.profile.as_deref()
    }

    fn set_section_conflict(&mut self, conflict: bool, _: &mut Context<Self>) {
        self.conflict = conflict;
    }

    /// The write the machine asked for: the trainer draft as it stands, through
    /// `ProfileWriter` with the revision check.
    fn save_section(&mut self, save: SectionSave, cx: &mut Context<Self>) {
        let (Some(base), Some(draft)) = (self.base.clone(), self.draft.clone()) else {
            return;
        };
        let Some(port) = self.port.clone() else {
            return;
        };
        let SectionSave {
            id,
            profile_name,
            expected,
            keep_mine,
        } = save;
        let written = draft.clone();
        let job = TrainerSaveJob {
            origin: id.into(),
            name: profile_name,
            base,
            draft,
            expected,
            keep_mine,
        };
        call(cx, port.save(job), move |tab: &mut Self, outcome, cx| {
            tab.finish_save(id, written, outcome, cx);
        })
        .detach();
    }

    /// The machine asked for the file as it is now ("Reload from disk").
    fn reload_section(&mut self, profile_name: &str, cx: &mut Context<Self>) {
        // Force a fresh load of the same profile.
        self.profile = None;
        self.seen_draft = None;
        self.sync_profile(profile_name, LaunchMethod::ProtonRun, cx);
    }

    /// A deferred profile switch completes once the outgoing writes settle. On
    /// failure the switch is retained: `sync_profile` already returns early for
    /// its target, so renders cannot retry the write on their own; only Retry, a
    /// conflict resolution or a later successful save (which re-enters here)
    /// completes it. The outgoing profile and its edits stay meanwhile.
    fn section_settled(&mut self, ok: bool, cx: &mut Context<Self>) {
        if !ok {
            return;
        }
        if let Some((profile, method)) = self.pending_switch.take() {
            self.switch_to(profile, method, cx);
        }
    }
}
