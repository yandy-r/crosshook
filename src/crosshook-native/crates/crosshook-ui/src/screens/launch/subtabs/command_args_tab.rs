//! The Command Arguments sub-tab's state: the curated catalog, the enabled
//! ids and the ordered custom tokens of the shown profile, autosaved through
//! the shared [`SectionAutosave`] runner as a `launch.command_arguments`
//! section save (no health invalidation). The drawing is in [`view`].
//!
//! Parity oracle: React `CommandArgumentsPanel.tsx` and
//! `useProfileLaunchAutosave.ts` (`toggleCommandArgument`,
//! `updateCommandArgumentsCustomArgs`, the command-arguments autosave
//! effect with Classic's 350 ms section debounce).
//!
//! - **Editing.** A toggle that conflicts with an enabled argument is
//!   refused with Classic's warning chip; any other toggle, and every token
//!   edit, add, remove or move, reports the record (normalized for save)
//!   once it changed. An invalid token reports nothing, so the profile keeps
//!   its last valid record while the user fixes the row.
//! - **Profile switch and clear** wait for running or queued writes, as the
//!   Environment tab's do; outside changes go through the machine, and only
//!   an explicit "Reload from disk" drops the draft's edits.

mod edits;
mod host;
mod view;

pub(super) use view::build;

use std::rc::Rc;

use crosshook_view_model::launch::options::{
    ArgSection, CommandArgCatalog, CommandArgs, CustomTokensDraft, ToggleBlocked,
};
use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::profile::autosave::{
    AutosavePolicy, AutosaveScope, AutosaveSection, AutosaveStatus, ExternalChange, SaveId,
};
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use crosshook_widgets::form::TextInputState;
use gpui::{App, AppContext as _, Context, Entity, Window};

use super::section::follow_rename;
use crate::bridge::{
    call, command_args_revision, CommandArgsLoad, CommandArgsSaveJob, CommandArgsSaveOutcome,
    LaunchOptionsPort, ProfileBase,
};
use crate::screens::profiles::section_autosave::{
    SectionAutosave, SectionAutosaveHost, SectionSave,
};

/// The Command Arguments sub-tab of one profile.
pub struct CommandArgsTab {
    port: Rc<dyn LaunchOptionsPort>,
    /// Shared with the view, which draws from it without a per-frame copy.
    catalog: Option<Rc<CommandArgCatalog>>,
    /// The catalog request is running.
    catalog_loading: bool,
    catalog_error: Option<String>,
    profile: Option<String>,
    method: LaunchMethod,
    base: Option<ProfileBase>,
    /// The saved record as last loaded or committed.
    record: Option<CommandArgs>,
    /// The enabled ids being edited.
    enabled: Vec<String>,
    /// The custom tokens being edited.
    tokens: CustomTokensDraft,
    /// The record last reported to the autosave (what a write sends).
    pending: Option<CommandArgs>,
    /// The detail-level tab shown.
    section: ArgSection,
    /// A refused toggle, shown on the chip until the next edit.
    blocked: Option<ToggleBlocked>,
    autosave: SectionAutosave,
    conflict: bool,
    load_generation: u64,
    loading: bool,
    load_error: Option<String>,
    reload_answers_machine: bool,
    reload_discards: bool,
    pending_clear: bool,
    pending_switch: Option<(String, LaunchMethod)>,
    /// One input per custom token row, by row id.
    inputs: Vec<(u64, Entity<TextInputState>)>,
}

impl CommandArgsTab {
    /// An idle tab over `port`; the catalog loads on the first profile.
    pub fn new(port: Rc<dyn LaunchOptionsPort>, cx: &mut Context<Self>) -> Self {
        Self {
            port,
            catalog: None,
            catalog_loading: false,
            catalog_error: None,
            profile: None,
            method: LaunchMethod::ProtonRun,
            base: None,
            record: None,
            enabled: Vec::new(),
            tokens: CustomTokensDraft::default(),
            pending: None,
            section: ArgSection::Recommended,
            blocked: None,
            autosave: SectionAutosave::new(AutosavePolicy::default(), cx),
            conflict: false,
            load_generation: 0,
            loading: false,
            load_error: None,
            reload_answers_machine: false,
            reload_discards: false,
            pending_clear: false,
            pending_switch: None,
            inputs: Vec::new(),
        }
    }

    /// The catalog, once loaded.
    pub fn catalog(&self) -> Option<&CommandArgCatalog> {
        self.catalog.as_deref()
    }

    /// The catalog, shared (the view holds it across the frame).
    pub(crate) fn shared_catalog(&self) -> Option<Rc<CommandArgCatalog>> {
        self.catalog.clone()
    }

    /// The catalog's load error, if it failed.
    pub fn catalog_error(&self) -> Option<&str> {
        self.catalog_error.as_deref()
    }

    /// The profile shown.
    pub fn profile(&self) -> Option<&str> {
        self.profile.as_deref()
    }

    /// The launch method the rows are drawn for.
    pub fn method(&self) -> LaunchMethod {
        self.method
    }

    /// The enabled ids being edited.
    pub fn enabled(&self) -> &[String] {
        &self.enabled
    }

    /// The custom tokens being edited.
    pub fn tokens(&self) -> &CustomTokensDraft {
        &self.tokens
    }

    /// Whether the record has been loaded.
    pub fn is_loaded(&self) -> bool {
        self.record.is_some()
    }

    /// The load error, if the last load failed.
    pub fn load_error(&self) -> Option<&str> {
        self.load_error.as_deref()
    }

    /// The saved record as last loaded or committed (tests).
    pub fn record(&self) -> Option<&CommandArgs> {
        self.record.as_ref()
    }

    /// The record as the tab holds it now (unsaved edits included), for the
    /// Steam Options preview: normalized as a save writes it (trimmed, blank
    /// tokens dropped), or the last reported record while a token is invalid,
    /// so the line matches what a launch runs. `None` before the first load.
    pub fn current(&self) -> Option<CommandArgs> {
        self.edited_record()
            .or_else(|| self.pending.clone())
            .or_else(|| self.record.clone())
    }

    /// The detail-level tab shown.
    pub fn section(&self) -> ArgSection {
        self.section
    }

    /// While a profile switch waits for the outgoing writes: the outgoing
    /// profile and the incoming one. The body is not editable meanwhile.
    pub fn switching(&self) -> Option<(&str, &str)> {
        let (to, _) = self.pending_switch.as_ref()?;
        Some((self.profile.as_deref()?, to.as_str()))
    }

    /// Whether a conflict waits for the user.
    pub fn conflict(&self) -> bool {
        self.conflict
    }

    /// Whether edits are waiting to be written.
    pub fn has_unsaved(&self) -> bool {
        self.autosave.has_unsaved()
    }

    /// The chip's status: a refused toggle's warning, else the machine's.
    pub fn autosave_status(&self) -> AutosaveStatus {
        match &self.blocked {
            Some(blocked) => AutosaveStatus::warning(blocked.label, Some(blocked.detail.clone())),
            None => self.autosave.status().clone(),
        }
    }

    // ---------------------------------------------------------------- profile

    /// Shows `profile`; see the Environment tab's `sync_profile` for the
    /// deferral rules, which this follows.
    pub fn sync_profile(
        &mut self,
        profile: Option<(String, LaunchMethod)>,
        cx: &mut Context<Self>,
    ) {
        let Some((profile, method)) = profile.filter(|(name, _)| !name.trim().is_empty()) else {
            self.clear(cx);
            return;
        };
        self.ensure_catalog(cx);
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
        self.record = None;
        self.enabled.clear();
        self.tokens = CustomTokensDraft::default();
        self.pending = None;
        self.blocked = None;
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

    fn ensure_catalog(&mut self, cx: &mut Context<Self>) {
        if self.catalog.is_some() || self.catalog_loading {
            return;
        }
        self.catalog_loading = true;
        call(
            cx,
            self.port.command_argument_catalog(),
            |tab: &mut Self, result, cx| {
                tab.catalog_loading = false;
                match result {
                    Ok(entries) => {
                        tab.catalog = Some(Rc::new(CommandArgCatalog::new(entries)));
                        tab.catalog_error = None;
                        // A profile that loaded first was normalized without
                        // the catalog: normalize its reported record now, so
                        // dropping unknown ids is not mistaken for an edit.
                        if let Some(pending) = tab.pending.take() {
                            tab.pending = Some(tab.normalized(&pending));
                        }
                    }
                    Err(error) => tab.catalog_error = Some(error.message),
                }
                cx.notify();
            },
        )
        .detach();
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
            self.port.load_command_arguments(profile),
            move |tab: &mut Self, result: Result<CommandArgsLoad, ServiceError>, cx| {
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

    /// Refetches after an app event, unless edits, a write, a load or a conflict are open.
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

    /// A revision-bearing profile change from the event bus, for the machine.
    pub fn on_external_change(&mut self, change: ExternalChange, cx: &mut Context<Self>) {
        self.section_external(change, cx);
    }

    fn has_unreported_edits(&self) -> bool {
        self.edited_record()
            .is_some_and(|record| Some(&record) != self.pending.as_ref())
    }

    /// Adopts a landed load (see the Environment tab's `adopt_load`).
    fn adopt_load(&mut self, load: CommandArgsLoad, cx: &mut Context<Self>) {
        let answers_machine = std::mem::take(&mut self.reload_answers_machine);
        let chosen_discard = std::mem::take(&mut self.reload_discards) && answers_machine;
        let unchanged = self.autosave.base_revision() == Some(&load.revision);
        let first = self.record.is_none();
        // The tab still shows the record it holds: no edit, reported or
        // typed, would be dropped by adopting the file. An invalid token
        // counts as an edit.
        let stands = self
            .record
            .as_ref()
            .is_some_and(|record| self.edited_record() == Some(self.normalized(record)));
        let discard = first || chosen_discard || stands;
        self.base = Some(load.base);
        self.record = Some(load.args.clone());
        if discard {
            self.enabled = load.args.enabled_argument_ids.clone();
            self.reseed_tokens(&load.args.custom_args);
            self.pending = Some(self.normalized(&load.args));
        }
        self.load_error = None;
        if first || answers_machine || !unchanged {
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

    /// The chip's Retry.
    pub fn retry(&mut self, cx: &mut Context<Self>) {
        self.section_retry(cx);
    }

    /// Resolves the open conflict.
    pub fn resolve_conflict(&mut self, keep_mine: bool, cx: &mut Context<Self>) {
        self.reload_discards = !keep_mine;
        self.section_resolve(keep_mine, cx);
    }
}
