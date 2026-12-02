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

use crosshook_view_model::hero::{TailScope, TrainerDraft, TrainerTail, MAX_TAIL_ROWS};
use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::library::SessionKind;
use crosshook_view_model::profile::autosave::{
    AutosaveEffect, AutosaveEvent, AutosaveInstant, AutosaveScope, AutosaveSection,
    ConflictResolution, ProfileAutosave, SaveId,
};
use crosshook_view_model::profile::editor::TrainerTypeOption;
use crosshook_view_model::ServiceError;
use crosshook_widgets::focus::{FocusId, FocusLayer};
use crosshook_widgets::form::{SelectState, TextInputState};
use crosshook_widgets::r#virtual::{LogChunk, LogRing, LogView, LogViewState};
use crosshook_widgets::theme::styles::{ButtonVariant, Tone};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, AppContext as _, Context, Entity, IntoElement as _, ParentElement as _,
    Styled as _, Task, Window,
};

use super::header::chip;
use super::{button, muted, section, HeroContext, HeroScreen};
use crate::bridge::{
    call, trainer_draft_revision, ProfileBase, SessionUpdate, TrainerLoad, TrainerPort,
    TrainerSaveJob, TrainerSaveOutcome,
};
use crate::platform::clipboard::Clipboard;

mod view;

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

    /// Shows `profile` (the hero's active profile): flushes the previous
    /// profile's pending edits, then loads its trainer draft. A reload of
    /// the same profile keeps unsaved edits (the hero summary reload must
    /// not overwrite them).
    pub fn sync_profile(&mut self, profile: &str, method: LaunchMethod, cx: &mut Context<Self>) {
        let profile = profile.trim().to_owned();
        if profile.is_empty() {
            return;
        }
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
        if self.profile.as_deref() == Some(profile.as_str()) {
            return;
        }
        // Write the previous profile's edits before leaving it.
        if self.profile.is_some() && self.machine.is_dirty() {
            let effects = self.machine.apply(AutosaveEvent::Flush, self.now(cx));
            self.apply_effects(effects, cx);
        }
        self.profile = Some(profile.clone());
        self.conflict = false;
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
        self.base = Some(base);
        self.draft = Some(draft);
        self.load_error = None;
        let scope = AutosaveScope::saved(self.profile.clone().unwrap_or_default(), method);
        let effects = self.machine.apply(
            AutosaveEvent::Loaded {
                scope,
                revision,
                reload_id: None,
            },
            self.now(cx),
        );
        self.seen_name = self.profile.clone();
        self.seen_draft = self.draft.clone();
        self.apply_effects(effects, cx);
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
                self.conflict = false;
                self.apply_effects(effects, cx);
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
        cx.notify();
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

fn fid(suffix: &str) -> FocusId {
    FocusId::from(format!("{PREFIX}.{suffix}"))
}

/// Builds the Trainer tab for the hero's active profile.
pub(super) fn build(
    trainer: &Entity<TrainerTab>,
    screen: &Entity<HeroScreen>,
    _ctx: &HeroContext,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (active, method) = {
        let vm = &screen.read(cx).vm;
        (
            vm.active_profile().unwrap_or_default().to_owned(),
            vm.profile()
                .and_then(|load| load.ready())
                .and_then(|profile| profile.method)
                .unwrap_or(LaunchMethod::ProtonRun),
        )
    };
    trainer.update(cx, |tab, cx| {
        tab.ensure_states(window, cx);
        if !active.is_empty() {
            tab.sync_profile(&active, method, cx);
        }
    });
    let weak = trainer.downgrade();
    let snapshot = trainer.read(cx);
    let draft = snapshot.draft.clone();
    let editable = snapshot.port.is_some() && draft.is_some();
    let (tone, label, detail) = snapshot.chip();
    let conflict = snapshot.conflict;
    let loading = snapshot.loading;
    let load_error = snapshot.load_error.clone();
    let tail_len = snapshot.tail.len();
    let log = snapshot.log.clone();
    let clipboard = snapshot.clipboard.clone();
    let types = snapshot.trainer_types.clone();
    let open_hook = snapshot.open_hook.clone();
    let path_state = snapshot.path_input.clone();
    let hook_name_state = snapshot.hook_name_input.clone();
    let hook_path_state = snapshot.hook_path_input.clone();
    let timeout_state = snapshot.timeout_input.clone();
    let type_select = snapshot.type_select.clone();
    let loading_select = snapshot.loading_select.clone();
    let method_select = snapshot.method_select.clone();
    let stage_select = snapshot.stage_select.clone();
    let fallback_select = snapshot.fallback_select.clone();

    let mut page = div().flex().flex_col().gap(theme.spacing(16.0));
    if !editable && draft.is_none() && !loading {
        page = page.child(muted(
            theme,
            "Trainer settings are read-only here. Edit in Profiles tab.",
        ));
    }
    if let Some(error) = &load_error {
        page = page.child(muted(
            theme,
            format!("Trainer settings could not be loaded: {error}"),
        ));
    }
    if loading && draft.is_none() {
        page = page.child(muted(theme, "Loading trainer settings…"));
    }
    if conflict {
        let keep = {
            let weak = weak.clone();
            button(
                theme,
                fid("conflict.keep"),
                "Keep my changes",
                None,
                ButtonVariant::Primary,
                move |_, cx| {
                    weak.update(cx, |tab, cx| tab.resolve_conflict(true, cx))
                        .ok();
                },
            )
        };
        let reload = {
            let weak = weak.clone();
            button(
                theme,
                fid("conflict.reload"),
                "Reload from disk",
                None,
                ButtonVariant::Secondary,
                move |_, cx| {
                    weak.update(cx, |tab, cx| tab.resolve_conflict(false, cx))
                        .ok();
                },
            )
        };
        page = page.child(
            section(theme, "Profile changed on disk")
                .child(muted(theme, "This profile changed outside CrossHook while you edited it. Keep your changes or reload the file."))
                .child(div().flex().gap(theme.spacing(8.0)).child(keep.build(focus, window, cx)).child(reload.build(focus, window, cx))),
        );
    }

    if let Some(draft) = &draft {
        page = page.child(view::trainer_section(
            draft,
            &types,
            editable,
            &path_state,
            &type_select,
            &loading_select,
            &weak,
            theme,
            focus,
            window,
            cx,
        ));
        page = page.child(view::hooks_section(
            draft,
            editable,
            tone,
            &label,
            detail.as_deref(),
            open_hook.as_deref(),
            &hook_name_state,
            &hook_path_state,
            &weak,
            theme,
            focus,
            window,
            cx,
        ));
        page = page.child(view::injection_section(
            draft,
            editable,
            &method_select,
            &stage_select,
            &fallback_select,
            &timeout_state,
            &weak,
            theme,
            focus,
            window,
            cx,
        ));
    }

    // Injection log tail: selectable, copyable, capped at 200 rows.
    let mut tail_card = section(theme, "Recent injection log")
        .child(muted(
            theme,
            "Runtime-only trainer lifecycle events for the selected profile.",
        ))
        .child(chip(theme, Tone::Neutral, tail_len.to_string()));
    if tail_len == 0 {
        tail_card = tail_card.child(muted(
            theme,
            "No trainer or injection events recorded for this profile in this session.",
        ));
    } else {
        let weak_log = weak.clone();
        let mut view = LogView::new(fid("log"), "Recent injection log", &log);
        if let Some(clipboard) = clipboard {
            view = view.on_copy(move |text, _, cx| clipboard.write_text(&text, cx));
            let _ = weak_log;
        }
        tail_card = tail_card.child(
            div()
                .h(theme.scaled(220.0))
                .child(view.build(focus, window, cx)),
        );
    }
    page = page.child(tail_card);
    page.into_any_element()
}

#[allow(clippy::too_many_arguments)]
#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::future::ready;

    use crosshook_view_model::hero::{InjectionLevel, InjectionRow, InjectionSource};
    use gpui::{AppContext as _, TestAppContext};

    use super::*;
    use crate::bridge::{trainer_test_load, InjectionSeverity, LocalFuture, TrainerSaveOutcome};

    #[derive(Default)]
    struct Backend {
        saves: Vec<(String, TrainerDraft)>,
        fail: bool,
        load_draft: TrainerDraft,
    }

    #[derive(Clone, Default)]
    struct Fake(Rc<RefCell<Backend>>);

    impl TrainerPort for Fake {
        fn load(&self, _name: String) -> LocalFuture<Result<TrainerLoad, ServiceError>> {
            let draft = self.0.borrow().load_draft.clone();
            Box::pin(ready(Ok(trainer_test_load(draft))))
        }

        fn save(&self, job: TrainerSaveJob) -> LocalFuture<TrainerSaveOutcome> {
            if self.0.borrow().fail {
                return Box::pin(ready(TrainerSaveOutcome::Failed(ServiceError::new(
                    crosshook_view_model::ServiceErrorKind::Internal,
                    "Disk is full.",
                ))));
            }
            self.0
                .borrow_mut()
                .saves
                .push((job.name.clone(), job.draft.clone()));
            let loaded = trainer_test_load(job.draft);
            let revision = crate::bridge::trainer_loaded_revision(&loaded.base);
            Box::pin(ready(TrainerSaveOutcome::Committed {
                loaded: Box::new(loaded),
                revision,
            }))
        }

        fn trainer_types(&self) -> LocalFuture<Result<Vec<TrainerTypeOption>, ServiceError>> {
            Box::pin(ready(Ok(vec![TrainerTypeOption {
                id: "unknown".into(),
                display_name: "Unknown".into(),
                requires_network: false,
            }])))
        }
    }

    fn injection(profile: &str, message: &str) -> SessionUpdate {
        SessionUpdate::Injection {
            severity: InjectionSeverity::Info,
            message: message.into(),
            profile_name: profile.into(),
            timestamp: "2026-06-05T12:00:00.000Z".into(),
            source: InjectionSource::Trainer,
            session_kind: SessionKind::Trainer,
            hook_name: None,
            unsupported_runtime: false,
        }
    }

    fn tab_with(fake: Fake, cx: &mut TestAppContext) -> Entity<TrainerTab> {
        cx.update(|cx| cx.new(|cx| TrainerTab::new(Some(Rc::new(fake)), None, cx)))
    }

    #[gpui::test]
    fn injection_rows_scope_to_the_trainer_session_and_cap_at_200(cx: &mut TestAppContext) {
        let tab = tab_with(Fake::default(), cx);
        tab.update(cx, |tab, cx| {
            tab.sync_profile("Synthetic Quest", LaunchMethod::ProtonRun, cx);
        });
        cx.run_until_parked();
        // Two trainer sessions and one game-kind row for the same profile.
        tab.update(cx, |tab, cx| {
            tab.on_session_update("trainer-1", &injection("Synthetic Quest", "own row"), cx);
            tab.on_session_update(
                "trainer-2",
                &injection("Synthetic Quest", "other session"),
                cx,
            );
            let mut game = injection("Synthetic Quest", "game row");
            if let SessionUpdate::Injection { session_kind, .. } = &mut game {
                *session_kind = SessionKind::Game;
            }
            tab.on_session_update("game-1", &game, cx);
            tab.on_session_update("trainer-1", &injection("Other Quest", "wrong profile"), cx);
        });
        assert_eq!(tab.read_with(cx, |tab, _| tab.tail_len()), 1);
        tab.update(cx, |tab, _| tab.log.flush());
        assert!(tab
            .read_with(cx, |tab, _| tab.log().shown_text())
            .contains("own row"));
        // The noted session ends; its rows stay and the next session joins.
        tab.update(cx, |tab, cx| {
            tab.on_session_update(
                "trainer-1",
                &SessionUpdate::Exited {
                    code: Some(0),
                    signal: None,
                },
                cx,
            );
            for index in 0..205 {
                tab.on_session_update(
                    "trainer-2",
                    &injection("Synthetic Quest", &format!("row {index}")),
                    cx,
                );
            }
        });
        assert_eq!(tab.read_with(cx, |tab, _| tab.tail_len()), MAX_TAIL_ROWS);
        tab.update(cx, |tab, _| tab.log.flush());
        let text = tab.read_with(cx, |tab, _| tab.log().shown_text());
        assert!(text.contains("row 204"));
        assert!(!text.contains("row 0\n") && !text.contains("other session"));
        let _ = InjectionLevel::Info;
        let _ = InjectionRow {
            id: 0,
            timestamp: String::new(),
            profile_name: String::new(),
            session_id: String::new(),
            session_kind: SessionKind::Trainer,
            level: InjectionLevel::Info,
            source: InjectionSource::Trainer,
            message: String::new(),
            hook_name: None,
            unsupported_runtime: false,
        };
    }

    #[gpui::test]
    fn trainer_edits_autosave_on_flush_and_failures_keep_the_draft(cx: &mut TestAppContext) {
        let fake = Fake::default();
        let tab = tab_with(fake.clone(), cx);
        tab.update(cx, |tab, cx| {
            tab.sync_profile("Synthetic Quest", LaunchMethod::ProtonRun, cx);
        });
        cx.run_until_parked();
        tab.update(cx, |tab, cx| {
            tab.draft.as_mut().unwrap().injection.timeout_ms = 2500;
            tab.edited(cx);
            assert!(tab.has_unsaved(), "the edit waits for the debounce/flush");
            tab.flush(cx);
        });
        cx.run_until_parked();
        assert_eq!(fake.0.borrow().saves.len(), 1);
        assert_eq!(fake.0.borrow().saves[0].1.injection.timeout_ms, 2500);
        assert!(!tab.read_with(cx, |tab, _| tab.has_unsaved()));

        fake.0.borrow_mut().fail = true;
        tab.update(cx, |tab, cx| {
            tab.draft.as_mut().unwrap().injection.timeout_ms = 1200;
            tab.edited(cx);
            tab.flush(cx);
        });
        cx.run_until_parked();
        // The failed write keeps the edited draft and reports the error.
        assert_eq!(
            tab.read_with(cx, |tab, _| tab.draft().unwrap().injection.timeout_ms),
            1200
        );
        assert!(tab.read_with(cx, |tab, _| tab.has_unsaved()));
    }

    #[gpui::test]
    fn a_save_finishing_after_a_profile_switch_never_adopts_the_old_base(cx: &mut TestAppContext) {
        let fake = Fake::default();
        let tab = tab_with(fake.clone(), cx);
        tab.update(cx, |tab, cx| {
            tab.sync_profile("Alpha", LaunchMethod::ProtonRun, cx);
        });
        cx.run_until_parked();
        // Start Alpha's write, then switch to Beta before it lands.
        tab.update(cx, |tab, cx| {
            tab.draft.as_mut().unwrap().injection.timeout_ms = 2500;
            tab.edited(cx);
            tab.flush(cx);
            tab.sync_profile("Beta", LaunchMethod::ProtonRun, cx);
        });
        cx.run_until_parked();
        // Beta shows its own draft, and its next save is under Beta's name.
        assert_eq!(
            tab.read_with(cx, |tab, _| tab.draft().unwrap().injection.timeout_ms),
            0
        );
        tab.update(cx, |tab, cx| {
            tab.draft.as_mut().unwrap().injection.timeout_ms = 7;
            tab.edited(cx);
            tab.flush(cx);
        });
        cx.run_until_parked();
        let saves = &fake.0.borrow().saves;
        assert_eq!(saves.last().unwrap().0, "Beta");
        assert_eq!(saves.last().unwrap().1.injection.timeout_ms, 7);
    }

    #[gpui::test]
    fn refresh_refetches_a_clean_draft_and_preserves_a_dirty_one(cx: &mut TestAppContext) {
        let fake = Fake::default();
        let tab = tab_with(fake.clone(), cx);
        tab.update(cx, |tab, cx| {
            tab.sync_profile("Synthetic Quest", LaunchMethod::ProtonRun, cx);
        });
        cx.run_until_parked();
        fake.0.borrow_mut().load_draft.injection.timeout_ms = 999;
        tab.update(cx, |tab, cx| {
            tab.refresh_if_clean(LaunchMethod::ProtonRun, cx);
        });
        cx.run_until_parked();
        assert_eq!(
            tab.read_with(cx, |tab, _| tab.draft().unwrap().injection.timeout_ms),
            999
        );
        // A dirty draft is not overwritten by a refresh.
        tab.update(cx, |tab, cx| {
            tab.draft.as_mut().unwrap().injection.timeout_ms = 42;
            tab.edited(cx);
        });
        fake.0.borrow_mut().load_draft.injection.timeout_ms = 555;
        tab.update(cx, |tab, cx| {
            tab.refresh_if_clean(LaunchMethod::ProtonRun, cx);
        });
        cx.run_until_parked();
        assert_eq!(
            tab.read_with(cx, |tab, _| tab.draft().unwrap().injection.timeout_ms),
            42
        );
    }

    #[gpui::test]
    fn a_foreign_profile_row_does_not_claim_the_tail_session(cx: &mut TestAppContext) {
        let tab = tab_with(Fake::default(), cx);
        tab.update(cx, |tab, cx| {
            tab.sync_profile("Beta", LaunchMethod::ProtonRun, cx);
        });
        cx.run_until_parked();
        tab.update(cx, |tab, cx| {
            // Still-running trainer A emits for its own profile first.
            tab.on_session_update("trainer-a", &injection("Alpha", "foreign row"), cx);
            tab.on_session_update("trainer-b", &injection("Beta", "own row"), cx);
        });
        assert_eq!(tab.read_with(cx, |tab, _| tab.tail_len()), 1);
        tab.update(cx, |tab, _| tab.log.flush());
        assert!(tab
            .read_with(cx, |tab, _| tab.log().shown_text())
            .contains("own row"));
    }
}
