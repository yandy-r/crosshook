//! How the Environment sub-tab drives its [`SectionAutosave`] runner: the
//! writes and reloads the machine asks for, and the settle hooks that
//! complete a deferred profile switch or clear.

use super::*;

impl SectionAutosaveHost for EnvironmentTab {
    fn autosave(&mut self) -> &mut SectionAutosave {
        &mut self.autosave
    }

    fn autosave_profile(&self) -> Option<&str> {
        self.profile.as_deref()
    }

    fn set_section_conflict(&mut self, conflict: bool, cx: &mut Context<Self>) {
        self.conflict = conflict;
        if conflict {
            conflict::open(self, cx);
        } else {
            conflict::close(self, cx);
        }
    }

    /// The write the machine asked for: the record as the table stands, through
    /// `ProfileWriter` with the revision check.
    fn save_section(&mut self, save: SectionSave, cx: &mut Context<Self>) {
        let (Some(base), Some(record)) = (self.base.clone(), self.pending.clone()) else {
            // Nothing to write (the tab was cleared): report it, so the runner
            // never keeps the write in flight.
            self.section_failed(
                save.id,
                crosshook_view_model::ServiceError::new(
                    crosshook_view_model::ServiceErrorKind::Cancelled,
                    "no environment variables are loaded",
                ),
                cx,
            );
            return;
        };
        let SectionSave {
            id,
            profile_name,
            keep_mine,
            ..
        } = save;
        follow_rename(&mut self.profile, &profile_name);
        let job = EnvironmentSaveJob {
            origin: id.into(),
            name: profile_name,
            base,
            env_vars: record.clone(),
            expected: self.autosave.base_revision().cloned(),
            keep_mine,
        };
        self.writes.push(WriteInFlight { id, record });
        let port = self.port.clone();
        call(
            cx,
            port.save_environment(job),
            move |tab: &mut Self, outcome, cx| {
                tab.finish_save(id, outcome, cx);
            },
        )
        .detach();
    }

    /// The machine asked for the file as it is now ("Reload from disk").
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

    /// A deferred profile switch completes once the outgoing writes settle.
    fn section_settled(&mut self, ok: bool, cx: &mut Context<Self>) {
        // A deferred clear completes either way: nothing shows the profile
        // any more, so a failed write has no one to retry it.
        if !ok {
            if self.pending_clear {
                self.clear_now(cx);
            }
            return;
        }
        // A valid row typed during the outgoing write, not yet blurred, is
        // written before the clear or switch drops the draft.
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
