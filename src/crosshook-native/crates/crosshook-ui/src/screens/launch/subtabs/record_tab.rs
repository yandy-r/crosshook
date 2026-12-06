//! [`RecordTab`]: the state of a launch sub-tab that autosaves one profile
//! section as a plain record (Optimizations, and the MangoHud and Gamescope
//! panels). A [`RecordSpec`] names the section and its port calls; the tab
//! keeps the profile, the optimistic draft ([`Optimistic`]) and the shared
//! [`SectionAutosave`] runner, and drives Classic's section debounce.
//!
//! - **Optimistic edits.** A control changes the draft on the same frame and
//!   reports it; the write runs in the background. A failed write rolls the
//!   draft back to the saved record and the chip shows "Failed to save" with
//!   Retry, which writes the failed record again.
//! - **Profile switch and clear** wait for running or queued writes, as the
//!   Command Arguments tab's do; outside changes go through the machine, and
//!   only an explicit "Reload from disk" drops the draft's edits.
//! - **Notices.** A tab-level status (a refused toggle, a preset result)
//!   shows on the chip until the next edit.

mod host;

use std::rc::Rc;

use crosshook_view_model::launch::options::Optimistic;
use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::profile::autosave::{
    AutosavePolicy, AutosaveScope, AutosaveSection, AutosaveStatus, ExternalChange, RevisionHash,
    SaveId,
};
use crosshook_view_model::ServiceError;
use gpui::{App, Context};

use super::section::follow_rename;
use crate::bridge::{
    call, LaunchOptionsPort, LocalFuture, ProfileBase, RecordLoad, RecordSaveJob, RecordSaveOutcome,
};
use crate::screens::profiles::section_autosave::{SectionAutosave, SectionAutosaveHost};

/// One autosaved record section: its record, its port calls and the state
/// only its tab keeps.
pub trait RecordSpec: 'static {
    /// The section as the tab holds it.
    type Record: Clone + PartialEq + std::fmt::Debug + 'static;
    /// What else the tab keeps (catalogs, view choices).
    type Extra: 'static;
    /// The autosave section the machine reports.
    const SECTION: AutosaveSection;
    /// What the switching notice calls the record ("optimizations").
    const NOUN: &'static str;
    /// Loads the section of profile `name`.
    fn load(
        port: &dyn LaunchOptionsPort,
        name: String,
    ) -> LocalFuture<Result<RecordLoad<Self::Record>, ServiceError>>;
    /// Writes one autosave job.
    fn save(
        port: &dyn LaunchOptionsPort,
        job: RecordSaveJob<Self::Record>,
    ) -> LocalFuture<RecordSaveOutcome<Self::Record>>;
    /// The revision of `base` with `record` written.
    fn revision(base: &ProfileBase, record: &Self::Record) -> RevisionHash;
}

/// The state of one record sub-tab. See the module docs.
pub struct RecordTab<S: RecordSpec> {
    pub(super) port: Rc<dyn LaunchOptionsPort>,
    profile: Option<String>,
    method: LaunchMethod,
    base: Option<ProfileBase>,
    state: Optimistic<S::Record>,
    /// The record last reported to the autosave (what a write sends).
    pending: Option<S::Record>,
    /// A tab-level status shown on the chip until the next edit.
    notice: Option<AutosaveStatus>,
    autosave: SectionAutosave,
    conflict: bool,
    load_generation: u64,
    loading: bool,
    load_error: Option<String>,
    reload_answers_machine: bool,
    reload_discards: bool,
    pending_clear: bool,
    pending_switch: Option<(String, LaunchMethod)>,
    /// What only this tab keeps.
    pub(super) extra: S::Extra,
}

impl<S: RecordSpec> RecordTab<S> {
    /// An idle tab over `port`.
    pub fn with_extra(port: Rc<dyn LaunchOptionsPort>, extra: S::Extra, cx: &App) -> Self {
        Self {
            port,
            profile: None,
            method: LaunchMethod::ProtonRun,
            base: None,
            state: Optimistic::default(),
            pending: None,
            notice: None,
            autosave: SectionAutosave::new(AutosavePolicy::default(), cx),
            conflict: false,
            load_generation: 0,
            loading: false,
            load_error: None,
            reload_answers_machine: false,
            reload_discards: false,
            pending_clear: false,
            pending_switch: None,
            extra,
        }
    }

    /// The profile shown.
    pub fn profile(&self) -> Option<&str> {
        self.profile.as_deref()
    }

    /// The launch method the tab is drawn for.
    pub fn method(&self) -> LaunchMethod {
        self.method
    }

    /// The record the controls show; `None` before the first load.
    pub fn draft(&self) -> Option<&S::Record> {
        self.state.draft()
    }

    /// The saved record as last loaded or committed.
    pub fn record(&self) -> Option<&S::Record> {
        self.state.saved()
    }

    /// Whether the record has been loaded.
    pub fn is_loaded(&self) -> bool {
        self.state.saved().is_some()
    }

    /// The load error, if the last load failed.
    pub fn load_error(&self) -> Option<&str> {
        self.load_error.as_deref()
    }

    /// While a profile switch waits for the outgoing writes: the outgoing
    /// profile and the incoming one. The body is not editable meanwhile.
    pub fn switching(&self) -> Option<(&str, &str)> {
        let (to, _) = self.pending_switch.as_ref()?;
        Some((self.profile.as_deref()?, to.as_str()))
    }

    /// The deferred-switch notice, while one waits.
    pub fn switching_notice(&self) -> Option<String> {
        self.switching()
            .map(|(from, to)| format!("Saving {from}'s {} before showing {to}…", S::NOUN))
    }

    /// Whether a conflict waits for the user.
    pub fn conflict(&self) -> bool {
        self.conflict
    }

    /// Whether edits are waiting to be written.
    pub fn has_unsaved(&self) -> bool {
        self.autosave.has_unsaved()
    }

    /// The chip's status: a notice, else a rolled-back write, else the machine's.
    pub fn autosave_status(&self) -> AutosaveStatus {
        self.notice
            .clone()
            .or_else(|| self.state.status())
            .unwrap_or_else(|| self.autosave.status().clone())
    }

    /// Shows `status` on the chip until the next edit.
    pub(super) fn set_notice(&mut self, status: AutosaveStatus, cx: &mut Context<Self>) {
        self.notice = Some(status);
        cx.notify();
    }

    // ---------------------------------------------------------------- editing

    /// The user changed the draft to `next`: it shows on this frame and is
    /// reported to the autosave.
    pub(super) fn edit(&mut self, next: S::Record, cx: &mut Context<Self>) {
        // Nothing is loaded yet (or a switch waits): an edit would be lost.
        if self.pending_switch.is_some() {
            return;
        }
        self.notice = None;
        if self.state.edit(next) {
            self.report(cx);
        } else {
            cx.notify();
        }
    }

    /// Reports the draft to the autosave once it changed.
    fn report(&mut self, cx: &mut Context<Self>) {
        let (Some(base), Some(draft)) = (self.base.as_ref(), self.state.draft().cloned()) else {
            cx.notify();
            return;
        };
        if self.pending.as_ref() == Some(&draft) {
            cx.notify();
            return;
        }
        let revision = S::revision(base, &draft);
        self.pending = Some(draft);
        self.section_edited(S::SECTION, revision, cx);
    }

    // ---------------------------------------------------------------- profile

    /// Shows `profile` launching with `method`; `None` clears the tab. A
    /// switch waits for the outgoing profile's writes.
    pub fn sync_profile(
        &mut self,
        profile: Option<(String, LaunchMethod)>,
        cx: &mut Context<Self>,
    ) {
        let Some((profile, method)) = profile.filter(|(name, _)| !name.trim().is_empty()) else {
            self.clear(cx);
            return;
        };
        let profile = profile.trim().to_owned();
        if self.profile.as_deref() == Some(profile.as_str()) {
            self.pending_switch = None;
            self.pending_clear = false;
            if method != self.method {
                self.method = method;
                self.section_scope_changed(self.scope(), cx);
                cx.notify();
            }
            return;
        }
        if self
            .pending_switch
            .as_ref()
            .is_some_and(|(pending, _)| pending == &profile)
        {
            return;
        }
        if self.profile.is_some() && (self.autosave.has_unsaved() || self.autosave.is_saving()) {
            self.section_flush(cx);
            self.pending_clear = false;
            self.pending_switch = Some((profile, method));
            cx.notify();
            return;
        }
        self.switch_to(profile, method, cx);
    }

    /// Clears the tab once running or queued writes settle.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.pending_switch = None;
        if self.profile.is_some() {
            self.section_flush(cx);
            if self.autosave.is_saving() || self.autosave.has_unsaved() {
                self.pending_clear = true;
                cx.notify();
                return;
            }
        }
        self.clear_now(cx);
    }

    pub(super) fn clear_now(&mut self, cx: &mut Context<Self>) {
        self.pending_clear = false;
        self.pending_switch = None;
        self.section_discard(cx);
        self.load_generation += 1;
        self.profile = None;
        self.reset_record();
        self.loading = false;
        self.load_error = None;
        self.reload_answers_machine = false;
        self.reload_discards = false;
        cx.notify();
    }

    fn reset_record(&mut self) {
        self.base = None;
        self.state.clear();
        self.pending = None;
        self.notice = None;
    }

    fn scope(&self) -> AutosaveScope {
        AutosaveScope::saved(self.profile.clone().unwrap_or_default(), self.method)
    }

    fn switch_to(&mut self, profile: String, method: LaunchMethod, cx: &mut Context<Self>) {
        self.profile = Some(profile);
        self.method = method;
        self.section_reset(cx);
        self.reset_record();
        self.reload_answers_machine = false;
        self.begin_load(cx);
    }

    fn begin_load(&mut self, cx: &mut Context<Self>) {
        let Some(profile) = self.profile.clone() else {
            return;
        };
        self.load_generation += 1;
        let generation = self.load_generation;
        self.loading = true;
        self.load_error = None;
        call(
            cx,
            S::load(self.port.as_ref(), profile),
            move |tab: &mut Self, result, cx| {
                if tab.load_generation != generation {
                    return;
                }
                tab.loading = false;
                match result {
                    Ok(load) => tab.adopt_load(load, false, cx),
                    Err(error) => {
                        tab.load_error = Some(error.message);
                        cx.notify();
                    }
                }
            },
        )
        .detach();
        cx.notify();
    }

    /// Refetches after an app event, unless edits, a write, a load or a conflict are open.
    pub fn refresh_if_clean(&mut self, cx: &mut Context<Self>) {
        if self.profile.is_none()
            || self.loading
            || self.autosave.conflict()
            || self.autosave.is_saving()
            || self.autosave.has_unsaved()
            || self.state.draft() != self.pending.as_ref()
        {
            return;
        }
        self.reload_answers_machine = false;
        self.begin_load(cx);
    }

    /// A revision-bearing profile change from the event bus, for the machine.
    pub fn on_external_change(&mut self, change: ExternalChange, cx: &mut Context<Self>) {
        self.section_external(change, cx);
    }

    /// Adopts a landed load. The draft follows the file on the first load, a
    /// chosen "Reload from disk", `force` (a preset action rewrote the
    /// section) or when it holds no edits; otherwise the edits stay and are
    /// written onto the newer file.
    pub(super) fn adopt_load(
        &mut self,
        load: RecordLoad<S::Record>,
        force: bool,
        cx: &mut Context<Self>,
    ) {
        if force {
            // The section was rewritten after any load still running began:
            // that load must not land over this one.
            self.load_generation += 1;
            self.loading = false;
        }
        let answers_machine = std::mem::take(&mut self.reload_answers_machine);
        let chosen_discard = std::mem::take(&mut self.reload_discards) && answers_machine;
        let unchanged = self.autosave.base_revision() == Some(&load.revision);
        let first = !self.is_loaded();
        let discard = first || force || chosen_discard || !self.state.is_edited();
        self.base = Some(load.base);
        self.state.load(load.record.clone(), discard);
        if discard {
            self.pending = Some(load.record);
        }
        self.load_error = None;
        if first || force || answers_machine || !unchanged {
            self.section_loaded(self.scope(), load.revision, cx);
        }
        if !discard {
            self.report(cx);
        }
        self.section_settle(cx);
        cx.notify();
    }

    // ------------------------------------------------------------- host hooks

    /// Writes pending edits now.
    pub fn flush(&mut self, cx: &mut Context<Self>) {
        self.section_flush(cx);
    }

    /// Flushes, then runs `then` once the writes settle.
    pub fn settle_then(&mut self, then: Rc<dyn Fn(bool, &mut App)>, cx: &mut Context<Self>) {
        self.section_settle_then(then, cx);
    }

    /// The chip's Retry: a rolled-back write is put back and written at once;
    /// otherwise the machine retries.
    pub fn retry(&mut self, cx: &mut Context<Self>) {
        self.notice = None;
        if self.state.retry().is_some() {
            self.report(cx);
            self.section_flush(cx);
            return;
        }
        self.section_retry(cx);
    }

    /// Drops a rolled-back write: another write (a preset) replaces the
    /// section, so its Retry must not run alongside.
    pub(super) fn dismiss_failure(&mut self, cx: &mut Context<Self>) {
        if self.state.dismiss_failure() {
            cx.notify();
        }
    }

    /// Resolves the open conflict.
    pub fn resolve_conflict(&mut self, keep_mine: bool, cx: &mut Context<Self>) {
        self.reload_discards = !keep_mine;
        self.section_resolve(keep_mine, cx);
    }

    fn finish_save(
        &mut self,
        id: SaveId,
        written: S::Record,
        outcome: RecordSaveOutcome<S::Record>,
        cx: &mut Context<Self>,
    ) {
        match outcome {
            RecordSaveOutcome::Committed { loaded, revision } => {
                self.section_committed(
                    id,
                    revision,
                    |tab, _| {
                        // Only a current write cancels an older load.
                        tab.load_generation += 1;
                        tab.loading = false;
                        tab.adopt_committed(*loaded, &written);
                    },
                    cx,
                );
            }
            RecordSaveOutcome::ChangedOnDisk { revision } => {
                // The conflict owns the chip, not an older notice.
                self.notice = None;
                self.section_changed_on_disk(id, revision, cx);
            }
            RecordSaveOutcome::Failed(error) => {
                let message = error.message.clone();
                self.notice = None;
                self.section_failed(id, error, cx);
                if self.state.fail(written, message) {
                    // The draft shows the saved record again: report it, so
                    // the machine holds nothing to write and the tab's
                    // rolled-back status is what the chip shows. The settle
                    // above saw the failed write; nothing is left to write
                    // now, so a waiting switch or clear goes ahead.
                    self.report(cx);
                    self.section_settle(cx);
                }
            }
        }
    }

    /// Adopts a committed write's re-read base; edits made meanwhile stay.
    fn adopt_committed(&mut self, load: RecordLoad<S::Record>, written: &S::Record) {
        self.base = Some(load.base);
        self.state.commit(load.record.clone(), written);
        if self.state.draft() == Some(&load.record) {
            self.pending = Some(load.record);
        }
    }
}
