//! The Trainer tab (M2-10): trainer summary, loaded-DLL hooks, stored
//! injection configuration and the injection-log tail.
//!
//! Parity oracle: Classic `HeroDetailTrainerTab.tsx` with
//! `InjectionConfigPanel.tsx`, `LoadedDllHookListPanel.tsx`,
//! `InjectionLogTail.tsx` (200-row cap) and `useHeroTrainerAutosave.ts`.
//!
//! - **Editing.** The summary fields are the M2-04 trainer section's
//!   fields (path, type, loading mode, trainer gamescope) drawn with the
//!   same form primitives; the injection fields use the same selects and
//!   text inputs. Every edit feeds the M2-12 [`ProfileAutosave`] machine
//!   (`Trainer` section, 350 ms debounce) and writes through
//!   `ProfileWriter`, so the TOML is byte-identical to Classic. Without a
//!   trainer port the fields render read-only with "Edit in Profiles tab".
//! - **Tail.** [`TrainerTail`] (pure, 200 rows) scopes rows to the
//!   displayed profile and, while one is live, to its trainer session;
//!   with no live session the last session's rows stay. The rows mirror
//!   into a [`LogViewState`] over a 200-row [`LogRing`], so they are
//!   selectable and copyable and a flood costs one append per frame.
//!   Nothing is persisted.
//! - **Mods.** The Classic "Installed mods" section is not ported here;
//!   it stays in the Profiles editor surface (follow-up).

use std::rc::Rc;
use std::time::Duration;

use crate::bridge::{
    call, trainer_draft_revision, ProfileBase, SessionUpdate, TrainerLoad, TrainerPort,
    TrainerSaveJob, TrainerSaveOutcome,
};
use crate::platform::clipboard::Clipboard;
use crosshook_view_model::hero::{TailScope, TrainerDraft, TrainerTail, MAX_TAIL_ROWS};
use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::library::SessionKind;
use crosshook_view_model::profile::autosave::{
    AutosaveEffect, AutosaveEvent, AutosaveInstant, AutosaveScope, AutosaveSection,
    ConflictResolution, ProfileAutosave, SaveId,
};
use crosshook_view_model::profile::editor::TrainerTypeOption;
use crosshook_view_model::ServiceError;
use crosshook_widgets::form::{SelectState, TextInputState};
use crosshook_widgets::r#virtual::{LogChunk, LogRing, LogViewState};
use crosshook_widgets::theme::styles::Tone;
use gpui::{App, AppContext as _, Context, Entity, Task, Window};

mod view;

pub(super) use view::build;

/// Focus id prefix of the Trainer tab's controls.
pub const PREFIX: &str = "hero.trainer";

/// Receives every update of a started launch session (the shell wires
/// the launch flow's sink to the hero's trainer tail).
pub type TrainerSink =
    Rc<dyn Fn(crosshook_view_model::library::SessionId, SessionUpdate, &mut App)>;

struct InFlight {
    id: SaveId,
    name: String,
    draft: TrainerDraft,
    keep_mine: bool,
}

/// Trainer tab state: the draft, its autosave machine and the tail.
pub struct TrainerTab {
    port: Option<Rc<dyn TrainerPort>>,
    clipboard: Option<Rc<dyn Clipboard>>,
    profile: Option<String>,
    base: Option<ProfileBase>,
    draft: Option<TrainerDraft>,
    trainer_types: Vec<TrainerTypeOption>,
    machine: ProfileAutosave,
    seen_name: Option<String>,
    seen_draft: Option<TrainerDraft>,
    epoch: std::time::Instant,
    timer: Option<Task<()>>,
    in_flight: Vec<InFlight>,
    keep_mine: bool,
    conflict: bool,
    load_generation: u64,
    loading: bool,
    load_error: Option<String>,
    /// Draft shown when the in-flight load started; an edit made during
    /// the load survives its adoption.
    load_snapshot: Option<TrainerDraft>,
    /// A profile switch waiting for the outgoing profile's writes to
    /// settle; the outgoing draft stays until then.
    pending_switch: Option<(String, LaunchMethod)>,
    /// Handoff waiters woken once writes settle (committed or failed).
    settle_waiters: Vec<Rc<dyn Fn(bool, &mut gpui::App)>>,
    tail: TrainerTail,
    tail_profile: String,
    trainer_session: Option<String>,
    log: LogViewState,
    hook_counter: u64,
    open_hook: Option<String>,
    path_input: Option<Entity<TextInputState>>,
    hook_name_input: Option<Entity<TextInputState>>,
    hook_path_input: Option<Entity<TextInputState>>,
    timeout_input: Option<Entity<TextInputState>>,
    type_select: Entity<SelectState>,
    loading_select: Entity<SelectState>,
    method_select: Entity<SelectState>,
    stage_select: Entity<SelectState>,
    fallback_select: Entity<SelectState>,
}

impl TrainerTab {
    /// An idle tab. `port` is `None` without a backend (read-only).
    pub fn new(
        port: Option<Rc<dyn TrainerPort>>,
        clipboard: Option<Rc<dyn Clipboard>>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            port,
            clipboard,
            profile: None,
            base: None,
            draft: None,
            trainer_types: Vec::new(),
            machine: ProfileAutosave::new(AutosaveScope::default(), None),
            seen_name: None,
            seen_draft: None,
            epoch: cx.background_executor().now(),
            timer: None,
            in_flight: Vec::new(),
            keep_mine: false,
            conflict: false,
            load_generation: 0,
            loading: false,
            load_error: None,
            load_snapshot: None,
            pending_switch: None,
            settle_waiters: Vec::new(),
            tail: TrainerTail::new(),
            tail_profile: String::new(),
            trainer_session: None,
            log: LogViewState::new(LogRing::new(
                MAX_TAIL_ROWS,
                crosshook_widgets::r#virtual::ring::DEFAULT_MAX_BYTES,
            )),
            hook_counter: 1,
            open_hook: None,
            path_input: None,
            hook_name_input: None,
            hook_path_input: None,
            timeout_input: None,
            type_select: cx.new(|_| SelectState::new()),
            loading_select: cx.new(|_| SelectState::new()),
            method_select: cx.new(|_| SelectState::new()),
            stage_select: cx.new(|_| SelectState::new()),
            fallback_select: cx.new(|_| SelectState::new()),
        }
    }

    /// The profile the tab edits, if any.
    pub fn profile(&self) -> Option<&str> {
        self.profile.as_deref()
    }

    /// The current draft (tests).
    pub fn draft(&self) -> Option<&TrainerDraft> {
        self.draft.as_ref()
    }

    /// Kept tail rows (tests).
    pub fn tail_len(&self) -> usize {
        self.tail.len()
    }

    /// The tail's log state (tests read its text).
    pub fn log(&self) -> &LogViewState {
        &self.log
    }

    /// Whether edits are waiting to be written.
    pub fn has_unsaved(&self) -> bool {
        self.machine.is_dirty()
    }

    /// Creates the text-input states on first draw (they need a window).
    fn ensure_states(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.path_input.is_none() {
            self.path_input = Some(cx.new(|cx| TextInputState::new(window, cx)));
        }
        if self.hook_name_input.is_none() {
            self.hook_name_input = Some(cx.new(|cx| TextInputState::new(window, cx)));
        }
        if self.hook_path_input.is_none() {
            self.hook_path_input = Some(cx.new(|cx| TextInputState::new(window, cx)));
        }
        if self.timeout_input.is_none() {
            self.timeout_input = Some(cx.new(|cx| TextInputState::new(window, cx)));
        }
    }

    fn now(&self, cx: &Context<Self>) -> AutosaveInstant {
        let elapsed = cx
            .background_executor()
            .now()
            .saturating_duration_since(self.epoch);
        AutosaveInstant::from_millis(u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX))
    }

    /// Shows `profile` (the hero's active profile). While the outgoing
    /// profile still has unsaved edits or a running write, the switch is
    /// deferred (its draft stays, flushed) until those writes settle, so
    /// no edit is abandoned; a failed write keeps the outgoing profile
    /// (switch retained, never retried by renders) until Retry or a
    /// conflict resolution completes it.
    pub fn sync_profile(&mut self, profile: &str, method: LaunchMethod, cx: &mut Context<Self>) {
        let profile = profile.trim().to_owned();
        if profile.is_empty() {
            return;
        }
        if self.profile.as_deref() == Some(profile.as_str()) {
            // Returning to the shown profile cancels a deferred switch.
            self.pending_switch = None;
            return;
        }
        if self
            .pending_switch
            .as_ref()
            .is_some_and(|(pending, _)| pending == &profile)
        {
            return;
        }
        if self.profile.is_some() && (self.machine.is_dirty() || !self.in_flight.is_empty()) {
            let effects = self.machine.apply(AutosaveEvent::Flush, self.now(cx));
            self.apply_effects(effects, cx);
            self.pending_switch = Some((profile, method));
            cx.notify();
            return;
        }
        self.switch_to(profile, method, cx);
    }

    /// Switches the tab to `profile` now: the outgoing draft is dropped
    /// (its writes have settled), so a failed load cannot leave the old
    /// profile's settings editable under the new name.
    fn switch_to(&mut self, profile: String, method: LaunchMethod, cx: &mut Context<Self>) {
        if self.tail_profile != profile {
            self.tail.clear();
            self.log = LogViewState::new(LogRing::new(
                MAX_TAIL_ROWS,
                crosshook_widgets::r#virtual::ring::DEFAULT_MAX_BYTES,
            ));
            self.tail_profile = profile.clone();
            self.trainer_session = None;
            self.open_hook = None;
        }
        self.profile = Some(profile);
        self.conflict = false;
        self.base = None;
        self.draft = None;
        self.seen_name = None;
        self.seen_draft = None;
        self.load_snapshot = None;
        self.begin_load(method, cx);
        if self.trainer_types.is_empty() {
            if let Some(port) = self.port.clone() {
                call(cx, port.trainer_types(), |tab: &mut Self, result, cx| {
                    if let Ok(types) = result {
                        if !types.is_empty() {
                            tab.trainer_types = types;
                            cx.notify();
                        }
                    }
                })
                .detach();
            }
        }
        cx.notify();
    }

    /// Loads the current profile's draft (a newer load supersedes this one).
    fn begin_load(&mut self, method: LaunchMethod, cx: &mut Context<Self>) {
        let (Some(port), Some(profile)) = (self.port.clone(), self.profile.clone()) else {
            return;
        };
        self.load_generation += 1;
        let generation = self.load_generation;
        self.loading = true;
        self.load_error = None;
        self.load_snapshot = self.draft.clone();
        call(cx, port.load(profile), move |tab: &mut Self, result, cx| {
            if tab.load_generation != generation {
                return;
            }
            tab.loading = false;
            match result {
                Ok(load) => tab.adopt_load(load, method, cx),
                Err(error) => {
                    tab.load_error = Some(error.message.clone());
                    cx.notify();
                }
            }
        })
        .detach();
        cx.notify();
    }

    /// Refetches the current profile after it changed elsewhere (the
    /// Profiles editor, a resync). A draft with unsaved edits, a running
    /// write, a load or an open conflict is left alone: the revision
    /// check on its next save still protects the file.
    pub fn refresh_if_clean(&mut self, method: LaunchMethod, cx: &mut Context<Self>) {
        if self.profile.is_none()
            || self.loading
            || self.conflict
            || !self.in_flight.is_empty()
            || self.machine.is_dirty()
        {
            return;
        }
        self.begin_load(method, cx);
    }

    fn adopt_load(&mut self, load: TrainerLoad, method: LaunchMethod, cx: &mut Context<Self>) {
        let TrainerLoad {
            base,
            draft,
            revision,
        } = load;
        // An edit made while this load ran is kept by replaying only
        // the fields changed against the load-time snapshot onto the
        // loaded draft: unedited fields take the disk values, so a later
        // "Keep my changes" cannot mistake them for local edits and
        // overwrite an outside change.
        let edited_during_load = match (&self.load_snapshot, &self.draft) {
            (Some(snapshot), Some(current)) => current != snapshot,
            _ => false,
        };
        let snapshot = self.load_snapshot.take();
        self.base = Some(base);
        if edited_during_load {
            if let (Some(snapshot), Some(current)) = (snapshot, self.draft.clone()) {
                self.draft = Some(replay_changes(&snapshot, &current, draft));
            } else {
                self.draft = Some(draft);
            }
        } else {
            self.draft = Some(draft);
        }
        self.load_error = None;
        let scope = AutosaveScope::saved(self.profile.clone().unwrap_or_default(), method);
        let mut effects = self.machine.apply(
            AutosaveEvent::Loaded {
                scope,
                revision,
                reload_id: None,
            },
            self.now(cx),
        );
        if edited_during_load {
            if let (Some(base), Some(draft)) = (&self.base, &self.draft) {
                let revision = trainer_draft_revision(base, draft);
                effects.extend(self.machine.apply(
                    AutosaveEvent::Edit {
                        section: AutosaveSection::Trainer,
                        revision,
                    },
                    self.now(cx),
                ));
            }
        }
        self.seen_name = self.profile.clone();
        self.seen_draft = self.draft.clone();
        self.apply_effects(effects, cx);
        // A reload that discarded edits (conflict resolution) also
        // completes a retained profile switch.
        self.settle_check(cx);
        cx.notify();
    }

    /// Records a trainer edit and feeds the autosave machine.
    fn edited(&mut self, cx: &mut Context<Self>) {
        let (Some(base), Some(draft), Some(name)) = (&self.base, &self.draft, &self.profile) else {
            return;
        };
        if self.seen_draft.as_ref() == Some(draft) {
            return;
        }
        let revision = trainer_draft_revision(base, draft);
        let _ = name;
        let effects = self.machine.apply(
            AutosaveEvent::Edit {
                section: AutosaveSection::Trainer,
                revision,
            },
            self.now(cx),
        );
        self.seen_draft = Some(draft.clone());
        self.apply_effects(effects, cx);
        cx.notify();
    }

    fn apply_effects(&mut self, effects: Vec<AutosaveEffect>, cx: &mut Context<Self>) {
        for effect in effects {
            match effect {
                AutosaveEffect::ScheduleTick(_) => {}
                AutosaveEffect::Save(request) => self.start_save(request.id, cx),
                AutosaveEffect::ShowConflict(_) => {
                    self.conflict = true;
                    cx.notify();
                }
                AutosaveEffect::Reload { profile_name, .. } => {
                    self.conflict = false;
                    // Force a fresh load of the same profile.
                    self.profile = None;
                    self.seen_name = None;
                    self.seen_draft = None;
                    let method = LaunchMethod::ProtonRun;
                    self.sync_profile(&profile_name, method, cx);
                }
                AutosaveEffect::ShowStatus(_) => cx.notify(),
            }
        }
        self.sync_timer(cx);
    }

    fn sync_timer(&mut self, cx: &mut Context<Self>) {
        let at = self.machine.scheduled_tick();
        match at {
            None => self.timer = None,
            Some(at) => {
                let now = self.now(cx);
                let delay = Duration::from_millis(at.as_millis().saturating_sub(now.as_millis()));
                self.timer = Some(cx.spawn(async move |tab, cx| {
                    cx.background_executor().timer(delay).await;
                    tab.update(cx, |tab, cx| {
                        tab.timer = None;
                        let effects = tab.machine.apply(AutosaveEvent::Tick, tab.now(cx));
                        tab.apply_effects(effects, cx);
                    })
                    .ok();
                }));
            }
        }
    }

    fn start_save(&mut self, id: SaveId, cx: &mut Context<Self>) {
        let (Some(base), Some(draft), Some(name)) =
            (self.base.clone(), self.draft.clone(), self.profile.clone())
        else {
            return;
        };
        let Some(port) = self.port.clone() else {
            return;
        };
        let keep_mine = std::mem::take(&mut self.keep_mine);
        self.in_flight.push(InFlight {
            id,
            name: name.clone(),
            draft: draft.clone(),
            keep_mine,
        });
        let job = TrainerSaveJob {
            origin: id.into(),
            name,
            base,
            draft,
            expected: self.machine.base_revision().cloned(),
            keep_mine,
        };
        call(cx, port.save(job), move |tab: &mut Self, outcome, cx| {
            tab.finish_save(id, outcome, cx);
        })
        .detach();
    }

    fn finish_save(&mut self, id: SaveId, outcome: TrainerSaveOutcome, cx: &mut Context<Self>) {
        let position = self.in_flight.iter().position(|job| job.id == id);
        let job = position.map(|index| self.in_flight.remove(index));
        // A completion for a profile the tab no longer shows (the user
        // switched while the write ran) must not adopt its base or raise
        // its conflict here; the current profile's load already reset
        // the machine.
        let stale = job
            .as_ref()
            .is_none_or(|job| self.profile.as_deref() != Some(job.name.as_str()));
        if stale {
            cx.notify();
            return;
        }
        match outcome {
            TrainerSaveOutcome::Committed { loaded, revision } => {
                // Adopt the re-read base; edits made during the write stay
                // dirty against it through their own revision.
                let written = job.map(|job| job.draft);
                self.base = Some(loaded.base);
                if written.as_ref() == self.draft.as_ref() {
                    self.draft = Some(loaded.draft.clone());
                    self.seen_draft = self.draft.clone();
                }
                let effects = self.machine.apply(
                    AutosaveEvent::SaveSucceeded {
                        id,
                        committed_rev: revision,
                    },
                    self.now(cx),
                );
                self.apply_effects(effects, cx);
                // A success can land while the machine holds a conflict
                // (a refresh adopted mid-save): the controls follow the
                // machine, never a blanket clear.
                self.conflict = matches!(
                    self.machine.state(),
                    crosshook_view_model::profile::autosave::AutosaveState::Conflict { .. }
                );
            }
            TrainerSaveOutcome::ChangedOnDisk { revision } => {
                let name = job.map(|job| job.name).unwrap_or_default();
                let mut effects = self.machine.apply(
                    AutosaveEvent::ExternalChange(
                        crosshook_view_model::profile::autosave::ExternalChange {
                            profile_name: Some(name),
                            reason:
                                crosshook_view_model::profile::autosave::ProfileChangeKind::Saved,
                            revision: Some(revision),
                            origin_save_id: None,
                        },
                    ),
                    self.now(cx),
                );
                effects.extend(self.machine.apply(
                    AutosaveEvent::SaveFailed {
                        id,
                        error: ServiceError::new(
                            crosshook_view_model::ServiceErrorKind::Cancelled,
                            "the profile changed on disk",
                        ),
                    },
                    self.now(cx),
                ));
                self.apply_effects(effects, cx);
            }
            TrainerSaveOutcome::Failed(error) => {
                if job.is_some_and(|job| job.keep_mine) {
                    self.keep_mine = true;
                }
                let effects = self
                    .machine
                    .apply(AutosaveEvent::SaveFailed { id, error }, self.now(cx));
                self.apply_effects(effects, cx);
            }
        }
        self.settle_check(cx);
        cx.notify();
    }

    /// Runs deferred work once no write is running: a pending profile
    /// switch (only on success; a failure keeps the outgoing profile and
    /// its edits) and the handoff waiters (with the outcome).
    fn settle_check(&mut self, cx: &mut Context<Self>) {
        if !self.in_flight.is_empty() {
            return;
        }
        let failed = self.conflict
            || self.machine.status().tone
                == crosshook_view_model::profile::autosave::AutosaveTone::Error;
        if self.machine.is_dirty() && !failed {
            return;
        }
        let ok = !self.machine.is_dirty();
        let waiters = std::mem::take(&mut self.settle_waiters);
        for waiter in waiters {
            waiter(ok, &mut *cx);
        }
        if ok {
            if let Some((profile, method)) = self.pending_switch.take() {
                self.switch_to(profile, method, cx);
            }
        }
        // On failure the pending switch is retained: `sync_profile`
        // already returns early for its target, so renders cannot retry
        // the write on their own — only Retry, a conflict resolution or
        // a later successful save (which re-enters here) completes it.
        // The outgoing profile and its edits stay meanwhile.
    }

    /// Flushes, then runs `then` once the writes settle (committed or
    /// definitively failed). Runs at once when nothing is pending. The
    /// Classic handoff waits on this so quitting cannot cancel a save.
    pub fn settle_then(&mut self, then: Rc<dyn Fn(bool, &mut gpui::App)>, cx: &mut Context<Self>) {
        if self.in_flight.is_empty() && !self.machine.is_dirty() {
            then(true, &mut *cx);
            return;
        }
        self.settle_waiters.push(then);
        self.flush(cx);
        self.settle_check(cx);
    }

    /// Writes pending edits now (profile switch, Classic handoff).
    pub fn flush(&mut self, cx: &mut Context<Self>) {
        let effects = self.machine.apply(AutosaveEvent::Flush, self.now(cx));
        self.apply_effects(effects, cx);
    }

    /// The chip's Retry.
    pub fn retry(&mut self, cx: &mut Context<Self>) {
        let effects = self.machine.apply(AutosaveEvent::RetryNow, self.now(cx));
        self.apply_effects(effects, cx);
    }

    /// Resolves the open conflict.
    pub fn resolve_conflict(&mut self, keep_mine: bool, cx: &mut Context<Self>) {
        self.conflict = false;
        self.keep_mine = keep_mine;
        let resolution = if keep_mine {
            ConflictResolution::KeepMine
        } else {
            ConflictResolution::ReloadTheirs
        };
        let effects = self
            .machine
            .apply(AutosaveEvent::ResolveConflict(resolution), self.now(cx));
        self.apply_effects(effects, cx);
        cx.notify();
    }

    /// Notes the live trainer session of the displayed profile. `None`
    /// (the session ended) keeps the retained tail profile-scoped.
    pub fn note_session(&mut self, session: Option<String>) {
        self.trainer_session = session;
    }

    /// Feeds one session update: injection rows scoped to the displayed
    /// profile (and to the live trainer session, when one is noted) join
    /// the tail and the log view. Game log lines never reach here. An
    /// `Exited` for the noted session returns the tail to profile scope,
    /// keeping its rows.
    pub fn on_session_update(
        &mut self,
        session_id: &str,
        update: &SessionUpdate,
        cx: &mut Context<Self>,
    ) {
        if matches!(update, SessionUpdate::Exited { .. }) {
            if self.trainer_session.as_deref() == Some(session_id) {
                self.trainer_session = None;
            }
            return;
        }
        let Some(row) = update.injection_row(session_id) else {
            return;
        };
        // Only a row for the displayed profile itself may name the live
        // session; a foreign profile's row must not pin this tail to its
        // session before the profile filter rejects it.
        let profile_scope = TailScope {
            profile_name: self.tail_profile.clone(),
            session_id: None,
            session_kind: Some(SessionKind::Trainer),
        };
        if !TrainerTail::accepts(&profile_scope, &row) {
            return;
        }
        // The first matching injection names its (trainer) session live.
        if self.trainer_session.is_none() {
            self.trainer_session = Some(session_id.to_owned());
        }
        let scope = TailScope {
            profile_name: self.tail_profile.clone(),
            session_id: self.trainer_session.clone(),
            session_kind: Some(SessionKind::Trainer),
        };
        if self.tail.push(&scope, row.clone()) {
            self.log.push(LogChunk::Lines(vec![row.line_text()]));
            cx.notify();
        }
    }

    /// Test seam: pushes a row through the same scoping as a live update.
    #[cfg(any(test, feature = "test-support"))]
    pub fn push_test_row(
        &mut self,
        session_id: &str,
        row: crosshook_view_model::hero::InjectionRow,
        cx: &mut Context<Self>,
    ) {
        let scope = TailScope {
            profile_name: self.tail_profile.clone(),
            session_id: self.trainer_session.clone(),
            session_kind: Some(SessionKind::Trainer),
        };
        if self.tail.push(&scope, row.clone()) {
            self.log.push(LogChunk::Lines(vec![row.line_text()]));
            cx.notify();
        }
        let _ = session_id;
    }

    /// The autosave chip text and tone (Classic trainer labels).
    fn chip(&self) -> (Tone, String, Option<String>) {
        use crosshook_view_model::profile::autosave::AutosaveTone as T;
        let status = self.machine.status();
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

/// `loaded` with only the fields `edited` changed against `snapshot`
/// applied: the merge baseline for edits made while a load ran.
fn replay_changes(
    snapshot: &TrainerDraft,
    edited: &TrainerDraft,
    loaded: TrainerDraft,
) -> TrainerDraft {
    let mut merged = loaded;
    if edited.trainer_path != snapshot.trainer_path {
        merged.trainer_path.clone_from(&edited.trainer_path);
    }
    if edited.trainer_type != snapshot.trainer_type {
        merged.trainer_type.clone_from(&edited.trainer_type);
    }
    if edited.loading_mode != snapshot.loading_mode {
        merged.loading_mode = edited.loading_mode;
    }
    if edited.gamescope_enabled != snapshot.gamescope_enabled {
        merged.gamescope_enabled = edited.gamescope_enabled;
        merged.gamescope_from_game = edited.gamescope_from_game;
    }
    let (before, after) = (&snapshot.injection, &edited.injection);
    if after.loaded_hooks != before.loaded_hooks {
        merged
            .injection
            .loaded_hooks
            .clone_from(&after.loaded_hooks);
    }
    if after.method != before.method {
        merged.injection.method = after.method;
    }
    if after.stage != before.stage {
        merged.injection.stage = after.stage;
    }
    if after.timeout_ms != before.timeout_ms {
        merged.injection.timeout_ms = after.timeout_ms;
    }
    if after.fallback != before.fallback {
        merged.injection.fallback = after.fallback;
    }
    merged
}

#[cfg(test)]
mod tests;
