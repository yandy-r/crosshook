//! The Trainer tab (M2-10): trainer summary, loaded-DLL hooks, stored
//! injection configuration and the injection-log tail.
//!
//! - **Editing.** The summary fields are the M2-04 trainer section's fields
//!   (path, type, loading mode, trainer gamescope) drawn with the same form
//!   primitives; the injection fields use the same selects and text inputs.
//!   Every edit feeds the M2-12 autosave machine
//!   (`crosshook_view_model::profile::autosave::ProfileAutosave`; `Trainer`
//!   section, 350 ms debounce) through the shared [`SectionAutosave`] runner
//!   and writes through `ProfileWriter`, so the TOML matches a full profile
//!   save. Without a trainer port the fields render read-only with "Edit in
//!   Profiles tab".
//! - **Tail.** [`TrainerTail`] (pure, 200 rows) scopes rows to the
//!   displayed profile and, while one is live, to its trainer session;
//!   with no live session the last session's rows stay. The rows mirror
//!   into a [`LogViewState`] over a 200-row [`LogRing`], so they are
//!   selectable and copyable and a flood costs one append per frame.
//!   Nothing is persisted.
//! - **Mods.** The "Installed mods" section is not drawn here; it stays in the
//!   Profiles editor surface (follow-up).

use std::rc::Rc;

use crate::bridge::{
    call, trainer_draft_revision, FileChooser, ProfileBase, SessionUpdate, TrainerLoad,
    TrainerPort, VersionPort,
};
use crate::platform::clipboard::Clipboard;
use crosshook_view_model::hero::{TrainerDraft, TrainerTail, MAX_TAIL_ROWS};
use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::profile::autosave::{AutosavePolicy, AutosaveScope, AutosaveSection};
use crosshook_view_model::profile::editor::TrainerTypeOption;
use crosshook_view_model::ServiceError;
use crosshook_widgets::form::{SelectState, TextInputState};
use crosshook_widgets::r#virtual::{LogChunk, LogRing, LogViewState};
use gpui::{App, AppContext as _, Context, Entity, Window};

use crate::screens::profiles::section_autosave::{SectionAutosave, SectionAutosaveHost};

mod autosave;
mod dll_browse;
mod merge;
mod tail;
mod version;
mod view;

pub use version::TrainerVersion;
pub(super) use view::build;

use merge::replay_changes;

/// Focus id prefix of the Trainer tab's controls.
pub const PREFIX: &str = "hero.trainer";

/// Receives every update of a started launch session (the shell wires
/// the launch flow's sink to the hero's trainer tail).
pub type TrainerSink =
    Rc<dyn Fn(crosshook_view_model::library::SessionId, SessionUpdate, &mut App)>;

/// Trainer tab state: the draft, its autosave runner and the tail.
pub struct TrainerTab {
    port: Option<Rc<dyn TrainerPort>>,
    clipboard: Option<Rc<dyn Clipboard>>,
    profile: Option<String>,
    base: Option<ProfileBase>,
    draft: Option<TrainerDraft>,
    trainer_types: Vec<TrainerTypeOption>,
    /// Drives the autosave machine; the tab keeps the draft and runs the writes.
    autosave: SectionAutosave,
    /// The draft as last reported to the autosave: an edit is reported once.
    seen_draft: Option<TrainerDraft>,
    /// The runner's conflict flag, which it publishes here; the tab draws it.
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
    tail: TrainerTail,
    tail_profile: String,
    trainer_session: Option<String>,
    log: LogViewState,
    hook_counter: u64,
    open_hook: Option<String>,
    /// Chooser of a DLL hook's path; `None` hides Browse.
    dll_chooser: Option<Rc<dyn FileChooser>>,
    /// Why the last DLL Browse failed, shown under the open hook's path.
    dll_browse_error: Option<String>,
    path_input: Option<Entity<TextInputState>>,
    hook_name_input: Option<Entity<TextInputState>>,
    hook_path_input: Option<Entity<TextInputState>>,
    timeout_input: Option<Entity<TextInputState>>,
    type_select: Entity<SelectState>,
    loading_select: Entity<SelectState>,
    method_select: Entity<SelectState>,
    stage_select: Entity<SelectState>,
    fallback_select: Entity<SelectState>,
    /// Discover's host for the TrainerDiscovery modal; `None` hides the entry.
    pub discover: Option<crate::screens::discover::DiscoverHost>,
    /// The window's overlays (set by the hero screen's owner once).
    pub overlays: Option<crosshook_widgets::overlay::Overlays>,
    /// The trainer chosen in the modal (runtime-only typed result).
    pub discovered: Option<crosshook_view_model::discovery::SelectedTrainer>,
    /// The Version section (badge, snapshot, manual version, acknowledge).
    version: Entity<TrainerVersion>,
}

impl TrainerTab {
    /// An idle tab. `port` is `None` without a backend (read-only);
    /// `version` is `None` without version tracking (the section hides).
    pub fn new(
        port: Option<Rc<dyn TrainerPort>>,
        clipboard: Option<Rc<dyn Clipboard>>,
        discover: Option<crate::screens::discover::DiscoverHost>,
        version: Option<Rc<dyn VersionPort>>,
        cx: &mut Context<Self>,
    ) -> Self {
        let version = cx.new(|_| TrainerVersion::new(version, clipboard.clone()));
        cx.observe(&version, |_, _, cx| cx.notify()).detach();
        Self {
            version,
            port,
            clipboard,
            discover,
            overlays: None,
            discovered: None,
            profile: None,
            base: None,
            draft: None,
            trainer_types: Vec::new(),
            autosave: SectionAutosave::new(AutosavePolicy::default(), cx),
            seen_draft: None,
            conflict: false,
            load_generation: 0,
            loading: false,
            load_error: None,
            load_snapshot: None,
            pending_switch: None,
            tail: TrainerTail::new(),
            tail_profile: String::new(),
            trainer_session: None,
            log: LogViewState::new(LogRing::new(
                MAX_TAIL_ROWS,
                crosshook_widgets::r#virtual::ring::DEFAULT_MAX_BYTES,
            )),
            hook_counter: 1,
            open_hook: None,
            dll_chooser: None,
            dll_browse_error: None,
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

    /// Gives the tab the window's overlays (the modal's stack).
    pub fn set_overlays(
        &mut self,
        overlays: crosshook_widgets::overlay::Overlays,
        cx: &mut Context<Self>,
    ) {
        let for_version = overlays.clone();
        self.version
            .update(cx, |version, _| version.set_overlays(for_version));
        self.overlays = Some(overlays);
    }

    /// Opens the TrainerDiscovery modal; the typed selection is stored in
    /// `discovered` and shown on the tab (it does not rewrite the trainer
    /// path: a catalog manifest is a profile, not a trainer executable).
    pub fn open_discovery(&mut self, cx: &mut Context<Self>) {
        let (Some(host), Some(overlays)) = (self.discover.clone(), self.overlays.clone()) else {
            return;
        };
        let me = cx.entity().downgrade();
        let on_selected: crate::screens::discover::modal::OnSelected =
            Rc::new(move |selected, cx| {
                me.update(cx, |tab, cx| {
                    tab.discovered = Some(selected);
                    cx.notify();
                })
                .ok();
            });
        if let Some((_, entity)) = crate::screens::discover::modal::open_trainer_discovery(
            &overlays,
            host,
            on_selected,
            cx,
        ) {
            // Forward the modal's async-load notifications to the tab (and
            // through it to the hero screen and shell) so results redraw.
            cx.observe(&entity, |_, _, cx| cx.notify()).detach();
        }
    }

    /// The Version section.
    pub fn version(&self) -> &Entity<TrainerVersion> {
        &self.version
    }

    /// Re-checks the shown profile's version status (an app event changed it).
    pub fn refresh_version(&self, cx: &mut Context<Self>) {
        self.version.update(cx, TrainerVersion::refresh);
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
        self.autosave.has_unsaved()
    }

    /// Whether a conflict with the file on disk waits for the user.
    pub fn conflict(&self) -> bool {
        self.autosave.conflict()
    }

    /// The autosave's status (its tone says whether the last write failed).
    pub fn autosave_status(&self) -> &crosshook_view_model::profile::autosave::AutosaveStatus {
        self.autosave.status()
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
        if self.profile.is_some() && (self.autosave.has_unsaved() || self.autosave.is_saving()) {
            self.section_flush(cx);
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
            // Rows fed before the tab first learned its profile (it is fed
            // from launch start but only syncs when shown) stay when they
            // belong to `profile`; the outgoing profile's rows go.
            self.tail.retain_profile(&profile);
            self.log = LogViewState::new(LogRing::new(
                MAX_TAIL_ROWS,
                crosshook_widgets::r#virtual::ring::DEFAULT_MAX_BYTES,
            ));
            let lines: Vec<String> = self
                .tail
                .rows()
                .iter()
                .map(crosshook_view_model::hero::InjectionRow::line_text)
                .collect();
            if !lines.is_empty() {
                self.log.push(LogChunk::Lines(lines));
            }
            self.tail_profile = profile.clone();
            self.trainer_session = None;
            self.open_hook = None;
        }
        self.version
            .update(cx, |version, cx| version.show(&profile, cx));
        self.profile = Some(profile);
        self.section_reset(cx);
        self.base = None;
        self.draft = None;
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
        call(
            cx,
            port.load(profile),
            move |tab: &mut Self, result: Result<TrainerLoad, ServiceError>, cx| {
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
            },
        )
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
            || self.autosave.conflict()
            || self.autosave.is_saving()
            || self.autosave.has_unsaved()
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
        self.section_loaded(scope, revision, cx);
        if edited_during_load {
            if let (Some(base), Some(draft)) = (&self.base, &self.draft) {
                let revision = trainer_draft_revision(base, draft);
                self.section_edited(AutosaveSection::Trainer, revision, cx);
            }
        }
        self.seen_draft = self.draft.clone();
        // A reload that discarded edits (conflict resolution) also
        // completes a retained profile switch.
        self.section_settle(cx);
        cx.notify();
    }
}

#[cfg(test)]
pub(crate) mod tests;
