//! The Environment sub-tab's state: the profile's custom environment
//! variables as an editable draft ([`EnvironmentDraft`]), autosaved through
//! the shared [`SectionAutosave`] runner and `ProfileWriter`, and the profile
//! switch that waits for the outgoing writes. The drawing is in [`view`] and
//! the conflict prompt in [`conflict`].
//!
//! Parity oracle: React `CustomEnvironmentVariablesSection.tsx`,
//! `useLaunchEnvironmentAutosave.ts` and `useProfileLaunchAutosaveEffects.ts`.
//!
//! - **Editing.** The table edits the draft; a key or value blur of a valid
//!   row, and an add or remove that changed the record, report the record to
//!   the machine ([`SectionAutosaveHost::section_edited`]), which writes it
//!   after Classic's 400 ms blur debounce with the revision check. An invalid
//!   table reports nothing, so the profile keeps its last valid record while
//!   the user fixes the row (Classic `applyRows`).
//! - **Profile switch.** While the outgoing profile has unsaved edits or a
//!   running write the switch waits for them to settle, as the Trainer tab
//!   does; a failed write keeps the outgoing profile until Retry or a conflict
//!   resolution completes it.
//! - **Outside changes.** `ProfilesChanged` for the shown profile refetches a
//!   clean draft ([`EnvironmentTab::refresh_if_clean`]); the draft reseeds
//!   unless it holds edits. A revision-bearing change
//!   ([`EnvironmentTab::on_external_change`]) goes to the machine, which
//!   reloads a clean section and raises a conflict for a dirty one.
//!
//! Approved difference: Classic's environment autosave is silent; the native
//! tab shows the shared autosave chip (YAN-885 asks for it).

use std::rc::Rc;

use crosshook_view_model::launch::options::{classic_trim, EnvVarRecord, EnvironmentDraft};
use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::profile::autosave::{
    AutosavePolicy, AutosaveScope, AutosaveSection, AutosaveStatus, ExternalChange,
};
use crosshook_view_model::ViewModel as _;
use crosshook_widgets::form::{KeyValueBlur, KeyValueRow, KeyValueTableState};
use crosshook_widgets::overlay::{ModalId, Overlays};
use gpui::{App, AppContext as _, Context, Entity, Window};

use super::section::follow_rename;
use crate::bridge::{
    call, environment_revision, EnvironmentLoad, EnvironmentSaveJob, EnvironmentSaveOutcome,
    LaunchOptionsPort, ProfileBase,
};
use crate::screens::profiles::section_autosave::{
    SectionAutosave, SectionAutosaveHost, SectionSave,
};

mod conflict;
mod edits;
mod host;
pub(crate) mod view;

use crate::screens::env_rows::diff_intents;

pub(super) use view::build;

/// A write the tab started and has not reported, with the record it sent.
struct WriteInFlight {
    id: crosshook_view_model::profile::autosave::SaveId,
    record: EnvVarRecord,
}

/// The Environment sub-tab of one profile.
pub struct EnvironmentTab {
    port: Rc<dyn LaunchOptionsPort>,
    overlays: Option<Overlays>,
    /// The conflict prompt's modal, while open.
    conflict_modal: Option<ModalId>,
    profile: Option<String>,
    method: LaunchMethod,
    /// The backend profile the record was read from.
    base: Option<ProfileBase>,
    /// The saved record as last loaded or committed.
    record: Option<EnvVarRecord>,
    draft: Option<EnvironmentDraft>,
    /// The record last reported to the autosave (what a write sends).
    pending: Option<EnvVarRecord>,
    /// Drives the autosave machine; the tab keeps the draft and runs the writes.
    autosave: SectionAutosave,
    /// The runner's conflict flag, which it publishes here; the view draws it.
    conflict: bool,
    load_generation: u64,
    loading: bool,
    load_error: Option<String>,
    /// The load in flight answers a reload the machine asked for.
    reload_answers_machine: bool,
    /// The user chose "Reload from disk": the next reload drops the draft's
    /// edits. An automatic reload keeps edits the machine has not seen.
    reload_discards: bool,
    /// The host cleared the tab while writes were running or queued: the
    /// clear completes once they settle.
    pending_clear: bool,
    /// A profile switch waiting for the outgoing profile's writes to settle.
    pending_switch: Option<(String, LaunchMethod)>,
    writes: Vec<WriteInFlight>,
    table: Option<Entity<KeyValueTableState>>,
}

impl EnvironmentTab {
    /// An idle tab over `port`. With `overlays`, the conflict prompt opens as
    /// a dialog; without one the view draws the Trainer tab's inline choice.
    pub fn new(
        port: Rc<dyn LaunchOptionsPort>,
        overlays: Option<Overlays>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            port,
            overlays,
            conflict_modal: None,
            profile: None,
            method: LaunchMethod::ProtonRun,
            base: None,
            record: None,
            draft: None,
            pending: None,
            autosave: SectionAutosave::new(AutosavePolicy::default(), cx),
            conflict: false,
            load_generation: 0,
            loading: false,
            load_error: None,
            reload_answers_machine: false,
            reload_discards: false,
            pending_clear: false,
            pending_switch: None,
            writes: Vec::new(),
            table: None,
        }
    }

    /// The profile whose variables the tab shows.
    pub fn profile(&self) -> Option<&str> {
        self.profile.as_deref()
    }

    /// The draft (tests).
    pub fn draft(&self) -> Option<&EnvironmentDraft> {
        self.draft.as_ref()
    }

    /// The saved record as last loaded or committed (tests).
    pub fn record(&self) -> Option<&EnvVarRecord> {
        self.record.as_ref()
    }

    /// The record as the tab holds it now (typed edits included), for the
    /// Steam Options preview; `None` before the first load.
    pub fn current_record(&self) -> Option<crosshook_view_model::launch::options::EnvVarRecord> {
        self.record.as_ref()?;
        // While a row is invalid, the last valid record (what a save writes).
        self.draft
            .as_ref()
            .and_then(EnvironmentDraft::pending_record)
            .or_else(|| self.pending.clone())
    }

    /// The optimizations the loaded profile enables (empty before a load).
    pub fn enabled_option_ids(&self) -> Vec<String> {
        self.base
            .as_ref()
            .map(crate::bridge::enabled_option_ids)
            .unwrap_or_default()
    }

    /// Replaces the record (ProtonDB's "Apply Suggested Env Vars"): the
    /// table shows `record` and the autosave writes it. Rows being edited
    /// are replaced, as Classic's resync does. Returns `false`, changing
    /// nothing, before a load or while a profile switch waits.
    pub fn replace_record(
        &mut self,
        record: crosshook_view_model::launch::options::EnvVarRecord,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.pending_switch.is_some() {
            return false;
        }
        let Some(draft) = self.draft.as_mut() else {
            return false;
        };
        draft.reseed(&record);
        self.report(cx);
        cx.notify();
        true
    }

    /// Puts back the `entries` of profile `profile` whose keys the record no
    /// longer has (a ProtonDB apply whose optimizations were not enabled).
    /// Returns `false` when the tab cannot take them (another profile, no
    /// load, or a switch waiting); the caller then writes them itself.
    pub fn restore_missing(
        &mut self,
        profile: &str,
        entries: Vec<(String, String)>,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.profile.as_deref() != Some(profile) || self.pending_switch.is_some() {
            return false;
        }
        let Some(mut record) = self.current_record() else {
            return false;
        };
        let before = record.len();
        for (key, value) in entries {
            record.entry(key).or_insert(value);
        }
        record.len() == before || self.replace_record(record, cx)
    }

    /// Whether the conflict prompt is open.
    pub fn conflict(&self) -> bool {
        self.conflict
    }

    /// Whether edits are waiting to be written.
    pub fn has_unsaved(&self) -> bool {
        self.autosave.has_unsaved()
    }

    /// The chip's status, with the machine's own labels.
    pub fn autosave_status(&self) -> &AutosaveStatus {
        self.autosave.status()
    }

    /// While a profile switch waits for the outgoing writes: the outgoing
    /// profile and the incoming one. The body is not editable meanwhile.
    pub fn switching(&self) -> Option<(&str, &str)> {
        let (to, _) = self.pending_switch.as_ref()?;
        Some((self.profile.as_deref()?, to.as_str()))
    }

    /// Whether a load is running.
    pub fn is_loading(&self) -> bool {
        self.loading
    }

    /// The load error, if the last load failed.
    pub fn load_error(&self) -> Option<&str> {
        self.load_error.as_deref()
    }

    /// The table's input states, created on first draw (they need a window).
    pub(crate) fn table_state(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<KeyValueTableState> {
        self.table
            .get_or_insert_with(|| cx.new(|cx| KeyValueTableState::new(window, cx)))
            .clone()
    }

    /// Whether the conflict prompt is a dialog (the host attached overlays).
    pub(crate) fn has_overlays(&self) -> bool {
        self.overlays.is_some()
    }

    // ---------------------------------------------------------------- profile

    /// Shows `profile` (the hero's active profile). While the outgoing
    /// profile still has unsaved edits or a running write, the switch is
    /// deferred until those writes settle, so no edit is abandoned; `None`
    /// clears the tab (the host flushes before it leaves).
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
            // Returning to the shown profile cancels a deferred switch or clear.
            self.pending_switch = None;
            self.pending_clear = false;
            if method != self.method {
                self.method = method;
                self.section_scope_changed(self.scope(), cx);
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
        // A valid edit typed but not yet blurred counts as unsaved too.
        self.report(cx);
        if self.profile.is_some() && (self.autosave.has_unsaved() || self.autosave.is_saving()) {
            self.section_flush(cx);
            self.pending_clear = false;
            self.pending_switch = Some((profile, method));
            cx.notify();
            return;
        }
        self.switch_to(profile, method, cx);
    }

    /// Clears the tab: no profile, no draft, and a landing write adopts nothing.
    /// Pending valid edits are written first: while a write runs or is
    /// queued behind one, the clear waits for them to settle (as a profile
    /// switch does). The runner then forgets the profile, so showing it again
    /// starts clean.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.pending_switch = None;
        if self.profile.is_some() {
            self.report(cx);
            self.section_flush(cx);
            if self.autosave.is_saving() || self.autosave.has_unsaved() {
                self.pending_clear = true;
                cx.notify();
                return;
            }
        }
        self.clear_now(cx);
    }

    /// Clears the tab at once (see [`Self::clear`]).
    pub(super) fn clear_now(&mut self, cx: &mut Context<Self>) {
        self.pending_clear = false;
        self.pending_switch = None;
        self.section_discard(cx);
        self.load_generation += 1;
        self.profile = None;
        self.base = None;
        self.record = None;
        self.draft = None;
        self.pending = None;
        self.loading = false;
        self.load_error = None;
        self.reload_answers_machine = false;
        self.reload_discards = false;
        conflict::close(self, cx);
        cx.notify();
    }

    fn scope(&self) -> AutosaveScope {
        AutosaveScope::saved(self.profile.clone().unwrap_or_default(), self.method)
    }

    /// Switches to `profile` now: the outgoing draft is dropped (its writes
    /// have settled), so a failed load cannot leave the old profile's
    /// variables editable under the new name.
    fn switch_to(&mut self, profile: String, method: LaunchMethod, cx: &mut Context<Self>) {
        self.profile = Some(profile);
        self.method = method;
        self.section_reset(cx);
        self.base = None;
        self.record = None;
        self.draft = None;
        self.pending = None;
        self.reload_answers_machine = false;
        self.begin_load(cx);
    }

    /// Loads the current profile's record (a newer load supersedes this one).
    fn begin_load(&mut self, cx: &mut Context<Self>) {
        let Some(profile) = self.profile.clone() else {
            return;
        };
        let port = self.port.clone();
        self.load_generation += 1;
        let generation = self.load_generation;
        self.loading = true;
        self.load_error = None;
        call(
            cx,
            port.load_environment(profile),
            move |tab: &mut Self,
                  result: Result<EnvironmentLoad, crosshook_view_model::ServiceError>,
                  cx| {
                if tab.load_generation != generation {
                    return;
                }
                tab.loading = false;
                match result {
                    Ok(load) => tab.adopt_load(load, cx),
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

    /// Refetches the current profile after it changed elsewhere (the Profiles
    /// editor, a resync). A draft with unsaved edits, a running write, a load
    /// or an open conflict is left alone: the revision check on its next save
    /// still protects the file.
    pub fn refresh_if_clean(&mut self, cx: &mut Context<Self>) {
        if self.profile.is_none()
            || self.loading
            || self.autosave.conflict()
            || self.autosave.is_saving()
            || self.autosave.has_unsaved()
            || self.has_unreported_edits()
        {
            return;
        }
        self.reload_answers_machine = false;
        self.begin_load(cx);
    }

    /// Whether a local edit is blocked by row validation. A blank placeholder
    /// and an unchanged legacy record don't count as local edits.
    pub(super) fn has_invalid_row_edits(&self) -> bool {
        self.draft.as_ref().is_some_and(|draft| {
            draft.has_errors()
                && (self.has_unreported_edits()
                    || draft
                        .rows
                        .iter()
                        .filter(|row| !classic_trim(&row.key).is_empty() || !row.value.is_empty())
                        .count()
                        > self.pending.as_ref().map_or(0, EnvVarRecord::len))
        })
    }

    /// Whether the draft holds typed edits not yet reported to the autosave.
    fn has_unreported_edits(&self) -> bool {
        self.draft
            .as_ref()
            .is_some_and(|draft| draft.to_env_vars() != self.pending.clone().unwrap_or_default())
    }

    /// A revision-bearing profile change from the event bus, for the machine.
    pub fn on_external_change(&mut self, change: ExternalChange, cx: &mut Context<Self>) {
        self.section_external(change, cx);
    }

    /// Adopts a landed load: the base and record always; the draft unless it
    /// holds edits (Classic's sync effect). A file that did not change since
    /// the machine last saw it (the echo of this tab's own write) resets
    /// nothing, so the "Saved automatically" hold runs its course.
    fn adopt_load(&mut self, load: EnvironmentLoad, cx: &mut Context<Self>) {
        let answers_machine = std::mem::take(&mut self.reload_answers_machine);
        let chosen_discard = std::mem::take(&mut self.reload_discards) && answers_machine;
        let unchanged = self.autosave.base_revision() == Some(&load.revision);
        let Some(draft) = self.draft.as_mut() else {
            self.base = Some(load.base);
            self.record = Some(load.env_vars.clone());
            self.draft = Some(EnvironmentDraft::from_env_vars(&load.env_vars));
            self.pending = Some(load.env_vars.clone());
            self.load_error = None;
            self.section_loaded(self.scope(), load.revision, cx);
            self.section_settle(cx);
            cx.notify();
            return;
        };
        let stands = draft.to_env_vars() == self.record.clone().unwrap_or_default();
        // Only "Reload from disk" drops edits; an automatic reload keeps the
        // ones the machine has not seen and reports them below.
        let discard = chosen_discard || stands;
        self.base = Some(load.base);
        self.record = Some(load.env_vars.clone());
        if discard {
            draft.reseed(&load.env_vars);
            self.pending = Some(load.env_vars.clone());
        }
        self.load_error = None;
        if answers_machine || !unchanged {
            self.section_loaded(self.scope(), load.revision, cx);
        }
        if !discard {
            self.report(cx);
        }
        // A reload that discarded edits also completes a retained profile switch.
        self.section_settle(cx);
        cx.notify();
    }

    // ------------------------------------------------------------- host hooks

    /// Writes pending edits now (leaving the tab, the Classic handoff).
    pub fn flush(&mut self, cx: &mut Context<Self>) {
        // A valid edit typed but not yet blurred is written too.
        self.report(cx);
        self.section_flush(cx);
    }

    /// Flushes, then runs `then` once the writes settle (committed or
    /// definitively failed). Runs at once when nothing is pending.
    pub fn settle_then(&mut self, then: Rc<dyn Fn(bool, &mut App)>, cx: &mut Context<Self>) {
        self.report(cx);
        self.section_settle_then(then, cx);
    }

    /// The chip's Retry.
    pub fn retry(&mut self, cx: &mut Context<Self>) {
        self.section_retry(cx);
    }

    /// Resolves the open conflict.
    pub fn resolve_conflict(&mut self, keep_mine: bool, cx: &mut Context<Self>) {
        self.reload_discards = !keep_mine;
        self.section_resolve(keep_mine, cx);
    }

    /// The chip's Resolve: shows the conflict prompt again.
    pub fn show_conflict(&mut self, cx: &mut Context<Self>) {
        conflict::open(self, cx);
    }
}
