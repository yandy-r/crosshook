//! How a [`RecordTab`] drives its [`SectionAutosave`] runner: the writes and
//! reloads the machine asks for, and the settle hooks that complete a deferred
//! profile switch or clear.

use crosshook_view_model::{ServiceError, ServiceErrorKind};

use super::*;
use crate::screens::profiles::section_autosave::SectionSave;

impl<S: RecordSpec> SectionAutosaveHost for RecordTab<S> {
    fn autosave(&mut self) -> &mut SectionAutosave {
        &mut self.autosave
    }

    fn autosave_profile(&self) -> Option<&str> {
        self.profile.as_deref()
    }

    fn set_section_conflict(&mut self, conflict: bool, cx: &mut Context<Self>) {
        if conflict {
            self.notice = None;
        }
        self.conflict = conflict;
        cx.notify();
    }

    fn save_section(&mut self, save: SectionSave, cx: &mut Context<Self>) {
        let Some(record) = self.pending.clone().filter(|_| self.profile.is_some()) else {
            self.section_failed(
                save.id,
                ServiceError::new(ServiceErrorKind::Cancelled, "nothing is loaded"),
                cx,
            );
            return;
        };
        let SectionSave {
            id,
            profile_name,
            keep_mine,
            expected,
        } = save;
        follow_rename(&mut self.profile, &profile_name);
        let written = record.clone();
        let job = RecordSaveJob {
            origin: id.into(),
            name: profile_name,
            record,
            expected,
            keep_mine,
        };
        call(
            cx,
            S::save(self.port.as_ref(), job),
            move |tab: &mut Self, outcome, cx| tab.finish_save(id, written, outcome, cx),
        )
        .detach();
    }

    fn reload_section(&mut self, profile_name: &str, cx: &mut Context<Self>) {
        follow_rename(&mut self.profile, profile_name);
        self.reload_answers_machine = true;
        self.begin_load(cx);
    }

    /// Reports an edit made during the write; while a switch or clear waits,
    /// it is written at once instead of after the debounce.
    fn section_report_pending(&mut self, cx: &mut Context<Self>) {
        let before = self.pending.clone();
        self.report(cx);
        let reported = self.pending != before;
        if reported && (self.pending_switch.is_some() || self.pending_clear) {
            self.section_flush(cx);
        }
    }

    fn section_settled(&mut self, ok: bool, cx: &mut Context<Self>) {
        if !ok {
            if self.pending_clear {
                self.clear_now(cx);
            }
            return;
        }
        self.report(cx);
        if self.autosave.has_unsaved() || self.autosave.is_saving() {
            self.section_flush(cx);
            return;
        }
        if self.pending_clear {
            self.clear_now(cx);
            return;
        }
        if let Some((profile, method)) = self.pending_switch.take() {
            self.switch_to(profile, method, cx);
        }
    }
}
