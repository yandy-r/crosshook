//! How the Command Arguments sub-tab drives its [`SectionAutosave`] runner: the
//! writes and reloads the machine asks for, and the settle hooks that
//! complete a deferred profile switch or clear.

use super::*;

impl SectionAutosaveHost for CommandArgsTab {
    fn autosave(&mut self) -> &mut SectionAutosave {
        &mut self.autosave
    }

    fn autosave_profile(&self) -> Option<&str> {
        self.profile.as_deref()
    }

    fn set_section_conflict(&mut self, conflict: bool, cx: &mut Context<Self>) {
        self.conflict = conflict;
        cx.notify();
    }

    fn save_section(&mut self, save: SectionSave, cx: &mut Context<Self>) {
        let Some(args) = self.pending.clone().filter(|_| self.profile.is_some()) else {
            self.section_failed(
                save.id,
                ServiceError::new(
                    ServiceErrorKind::Cancelled,
                    "no command arguments are loaded",
                ),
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
        let written = args.clone();
        let job = CommandArgsSaveJob {
            origin: id.into(),
            name: profile_name,
            args,
            method: self.method,
            expected,
            keep_mine,
        };
        call(
            cx,
            self.port.save_command_arguments(job),
            move |tab: &mut Self, outcome, cx| {
                tab.finish_save(id, written, outcome, cx);
            },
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
        // An edit made during the outgoing write is written before the clear
        // or switch drops it.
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
