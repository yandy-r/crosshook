//! Autosave wiring for the profile editor (M2-05): feeds the editor's state
//! into the M2-12 machine (`crosshook_view_model::profile::autosave`) and
//! turns the machine's effects into work for the view.
//!
//! [`AutosaveDriver`] is pure and toolkit-free: the view calls
//! [`AutosaveDriver::observe`] after every editor update with a snapshot of
//! the editor, and runs what comes back ([`Step`]). It never decides timing
//! or conflicts itself; the machine does.
//!
//! - **Edits.** Every draft change becomes `Edit { ProfileDraft, revision }`,
//!   where the revision is the draft as the writer would store it, so an
//!   edit typed back to the saved value is a no-op and every change while
//!   dirty restarts the debounce (the YAN-1987 Classic bug cannot happen:
//!   nothing depends on a dirty flag flipping).
//! - **Loads.** A completed editor load (a new profile, a reload the machine
//!   asked for, the post-save reload of a new profile) becomes `Loaded`.
//! - **Timer.** [`Step::timer`] is the machine's single wake-up, `None`
//!   while idle: the view keeps at most one one-shot timer and drops it when
//!   this says `None`.
//! - **Saves.** `Save` effects become [`SaveCommand`]s carrying the draft
//!   snapshot, the base it was edited from and the revision the file must
//!   still have. Their outcome comes back through
//!   [`AutosaveDriver::committed`], [`AutosaveDriver::changed_on_disk`] or
//!   [`AutosaveDriver::failed`].
//!
//! All state here is runtime-only.

use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::profile::autosave::{
    uncovered_after_keep_mine, AutosaveEffect, AutosaveEvent, AutosaveInstant, AutosaveScope,
    AutosaveSection, AutosaveStatus, ConflictDetails, ConflictResolution, ExternalChange,
    ProfileAutosave, ProfileChangeKind, ReloadId, RevisionHash, SaveId,
};
use crosshook_view_model::profile::editor::ProfileDraft;
use crosshook_view_model::ServiceError;

/// What the driver reads from the editor after each update.
#[derive(Debug, Clone, Copy)]
pub struct EditorSnapshot<'a, B> {
    /// A profile is open and no load is replacing it.
    pub ready: bool,
    /// The saved name; `None` for a new profile.
    pub name: Option<&'a str>,
    /// The loaded backend profile; `None` when nothing is open.
    pub base: Option<&'a B>,
    /// The current draft.
    pub draft: &'a ProfileDraft,
    /// The draft's Runner Method.
    pub method: LaunchMethod,
}

/// Revision functions over the backend profile `B` (the bridge's
/// `draft_revision` / `loaded_revision` in the app, plain fakes in tests).
#[derive(Clone, Copy)]
pub struct Revisions<B> {
    /// The draft applied to the base, as the writer would store it.
    pub draft: fn(&B, &ProfileDraft) -> RevisionHash,
    /// The base itself, unedited.
    pub loaded: fn(&B) -> RevisionHash,
}

/// One autosave write for the view to run.
#[derive(Debug, Clone, PartialEq)]
pub struct SaveCommand<B> {
    /// Echo in the outcome.
    pub id: SaveId,
    /// Saved profile name.
    pub name: String,
    /// The base the draft was edited from.
    pub base: B,
    /// The draft snapshot to write.
    pub draft: ProfileDraft,
    /// The revision the file must still have.
    pub expected: Option<RevisionHash>,
    /// Replay the edits onto the file as it is now ("Keep my changes").
    pub keep_mine: bool,
}

/// What the view does after one driver call.
#[derive(Debug, Clone, PartialEq)]
pub struct Step<B> {
    /// Writes to start, in order.
    pub saves: Vec<SaveCommand<B>>,
    /// Re-open this saved profile (the machine asked for a reload).
    pub reload: Option<String>,
    /// Show the conflict dialog.
    pub conflict: Option<ConflictDetails>,
    /// The chip changed to this status.
    pub status: Option<AutosaveStatus>,
    /// The one timer the view keeps; `None` drops it.
    pub timer: Option<AutosaveInstant>,
}

impl<B> Default for Step<B> {
    fn default() -> Self {
        Self {
            saves: Vec::new(),
            reload: None,
            conflict: None,
            status: None,
            timer: None,
        }
    }
}

/// A running write, as the editor's `Persisted` needs it.
#[derive(Debug, Clone, PartialEq)]
pub struct InFlightWrite {
    /// Profile written.
    pub name: String,
    /// The editor's name when it started, when that differs (a rename made
    /// elsewhere that "Keep my changes" followed).
    pub renamed_from: Option<String>,
    /// The draft snapshot written.
    pub draft: ProfileDraft,
}

#[derive(Debug, Clone)]
struct Seen {
    name: Option<String>,
    draft: ProfileDraft,
    method: LaunchMethod,
}

#[derive(Debug, Clone)]
struct InFlight {
    id: SaveId,
    name: String,
    /// The editor's name when the write started.
    opened_as: Option<String>,
    draft: ProfileDraft,
    keep_mine: bool,
}

/// The autosave driver for one editor. See the module docs.
pub struct AutosaveDriver<B> {
    machine: ProfileAutosave,
    revisions: Revisions<B>,
    seen: Option<Seen>,
    /// The editor went through a load since the last ready snapshot.
    loading: bool,
    reload: Option<(ReloadId, String)>,
    in_flight: Vec<InFlight>,
    keep_mine: bool,
    conflict: Option<ConflictDetails>,
    /// A new profile's first save: its post-save reload has not replaced
    /// this base revision yet, so the machine waits for it.
    first_reload: Option<RevisionHash>,
    /// "Keep my changes" followed an outside rename `(from, to)`: the
    /// machine targets `to` while the editor still shows `from` until the
    /// write is adopted.
    pending_rename: Option<(String, String)>,
    /// Changes that arrived while a "Keep my changes" write ran; replayed
    /// once it lands. Its tagged echo is then recognised by origin id.
    deferred: Vec<ExternalChange>,
}

impl<B: Clone> AutosaveDriver<B> {
    /// An idle driver with the default policy (350 ms debounce, Classic's).
    pub fn new(revisions: Revisions<B>) -> Self {
        Self {
            machine: ProfileAutosave::new(AutosaveScope::default(), None),
            revisions,
            seen: None,
            loading: false,
            reload: None,
            in_flight: Vec::new(),
            keep_mine: false,
            conflict: None,
            first_reload: None,
            pending_rename: None,
            deferred: Vec::new(),
        }
    }

    /// The chip's status.
    pub fn status(&self) -> &AutosaveStatus {
        self.machine.status()
    }

    /// Whether edits are not yet on disk (dirty, saving, failed or in
    /// conflict).
    pub fn has_unsaved(&self) -> bool {
        self.machine.is_dirty()
    }

    /// Whether a new profile's first save is waiting for its re-read; the
    /// Save button then saves through the editor, not the autosave.
    pub fn awaiting_first_reload(&self) -> bool {
        self.first_reload.is_some()
    }

    /// Whether a write is running.
    pub fn is_saving(&self) -> bool {
        !self.in_flight.is_empty()
    }

    /// The open conflict, if any.
    pub fn conflict(&self) -> Option<&ConflictDetails> {
        self.conflict.as_ref()
    }

    /// Feeds the editor's state after an update.
    pub fn observe(&mut self, editor: EditorSnapshot<'_, B>, now: AutosaveInstant) -> Step<B> {
        // While a write follows an outside rename, read the editor under the
        // name the machine targets, so no observation resets the machine.
        let renamed_draft;
        let target;
        let editor = match &self.pending_rename {
            Some((from, to)) if editor.name == Some(from.as_str()) => {
                target = to.clone();
                let mut draft = editor.draft.clone();
                if draft.identity.name.trim() == from {
                    draft.identity.name.clone_from(&target);
                }
                renamed_draft = draft;
                EditorSnapshot {
                    name: Some(target.as_str()),
                    draft: &renamed_draft,
                    ..editor
                }
            }
            _ => editor,
        };
        let mut effects = Vec::new();
        if !editor.ready {
            self.loading = true;
            return self.finish(effects, &editor);
        }
        let Some(base) = editor.base else {
            return self.finish(effects, &editor);
        };
        let scope = scope_of(&editor);
        let renamed = self
            .seen
            .as_ref()
            .is_none_or(|seen| seen.name.as_deref() != editor.name);
        let first_save = !self.loading
            && renamed
            && editor.name.is_some()
            && self.seen.as_ref().is_some_and(|seen| seen.name.is_none());
        if first_save {
            // The editor names the profile when its first save lands and
            // re-reads it a moment later; the base it holds until then is
            // not what is on disk.
            self.first_reload = Some((self.revisions.loaded)(base));
            self.remember(&editor);
            return self.finish(effects, &editor);
        }
        let mut loaded = std::mem::take(&mut self.loading) || renamed;
        if let Some(pending) = &self.first_reload {
            if *pending == (self.revisions.loaded)(base) {
                self.remember(&editor);
                return self.finish(effects, &editor);
            }
            self.first_reload = None;
            loaded = true;
        }
        if loaded {
            let reload_id = match &self.reload {
                Some((id, name)) if editor.name == Some(name.as_str()) => {
                    let id = *id;
                    self.reload = None;
                    Some(id)
                }
                _ => None,
            };
            if renamed {
                self.pending_rename = None;
                self.in_flight.clear();
                self.keep_mine = false;
                self.deferred.clear();
            }
            self.conflict = None;
            effects.extend(self.machine.apply(
                AutosaveEvent::Loaded {
                    scope: scope.clone(),
                    revision: (self.revisions.loaded)(base),
                    reload_id,
                },
                now,
            ));
            // Edits the load kept (made while it ran) are still to save.
            let revision = (self.revisions.draft)(base, editor.draft);
            if revision != (self.revisions.loaded)(base) {
                effects.extend(self.machine.apply(
                    AutosaveEvent::Edit {
                        section: AutosaveSection::ProfileDraft,
                        revision,
                    },
                    now,
                ));
            }
            self.remember(&editor);
        }
        let seen = self.seen.as_ref();
        if seen.is_some_and(|seen| seen.method != editor.method) || self.machine.scope() != &scope {
            effects.extend(
                self.machine
                    .apply(AutosaveEvent::ScopeChanged(scope.clone()), now),
            );
        }
        if self
            .seen
            .as_ref()
            .is_none_or(|seen| &seen.draft != editor.draft)
        {
            effects.extend(self.machine.apply(
                AutosaveEvent::Edit {
                    section: AutosaveSection::ProfileDraft,
                    revision: (self.revisions.draft)(base, editor.draft),
                },
                now,
            ));
        }
        self.remember(&editor);
        self.finish(effects, &editor)
    }

    /// The timer fired.
    pub fn tick(&mut self, editor: EditorSnapshot<'_, B>, now: AutosaveInstant) -> Step<B> {
        let effects = self.machine.apply(AutosaveEvent::Tick, now);
        self.finish(effects, &editor)
    }

    /// Writes everything now (route change, profile switch, window close,
    /// the Save button).
    pub fn flush(&mut self, editor: EditorSnapshot<'_, B>, now: AutosaveInstant) -> Step<B> {
        let effects = self.machine.apply(AutosaveEvent::Flush, now);
        self.finish(effects, &editor)
    }

    /// The chip's Retry.
    pub fn retry(&mut self, editor: EditorSnapshot<'_, B>, now: AutosaveInstant) -> Step<B> {
        let effects = self.machine.apply(AutosaveEvent::RetryNow, now);
        self.finish(effects, &editor)
    }

    /// The user resolved the conflict.
    pub fn resolve(
        &mut self,
        resolution: ConflictResolution,
        editor: EditorSnapshot<'_, B>,
        now: AutosaveInstant,
    ) -> Step<B> {
        if self.conflict.is_none() {
            return Step::default();
        }
        self.conflict = None;
        self.keep_mine = resolution == ConflictResolution::KeepMine;
        let effects = self
            .machine
            .apply(AutosaveEvent::ResolveConflict(resolution), now);
        let target = self.machine.scope().profile_name().to_owned();
        self.pending_rename = match editor.name {
            Some(from) if self.keep_mine && !target.is_empty() && from != target => {
                Some((from.to_owned(), target))
            }
            _ => None,
        };
        if let (Some((_, to)), Some(seen)) = (&self.pending_rename, self.seen.as_mut()) {
            seen.name = Some(to.clone());
        }
        self.finish(effects, &editor)
    }

    /// A profile changed on the event bus.
    pub fn external(
        &mut self,
        change: ExternalChange,
        editor: EditorSnapshot<'_, B>,
        now: AutosaveInstant,
    ) -> Step<B> {
        if self.in_flight.iter().any(|job| job.keep_mine) {
            self.deferred.push(change);
            return self.finish(Vec::new(), &editor);
        }
        let effects = self
            .machine
            .apply(AutosaveEvent::ExternalChange(change), now);
        self.finish(effects, &editor)
    }

    /// Replays changes deferred behind a "Keep my changes" write once none
    /// runs.
    /// `merged` names that write and the revision it left when it just
    /// landed: the changes its merge already holds are skipped (YAN-2825).
    fn replay_deferred(
        &mut self,
        merged: Option<(SaveId, &RevisionHash)>,
        now: AutosaveInstant,
    ) -> Vec<AutosaveEffect> {
        if self.in_flight.iter().any(|job| job.keep_mine) {
            return Vec::new();
        }
        let deferred = std::mem::take(&mut self.deferred);
        let deferred = match merged {
            Some((id, revision)) => uncovered_after_keep_mine(deferred, id, Some(revision)),
            None => deferred,
        };
        let mut effects = Vec::new();
        for change in deferred {
            effects.extend(
                self.machine
                    .apply(AutosaveEvent::ExternalChange(change), now),
            );
        }
        effects
    }

    /// The editor is about to take `name` from a write that followed an
    /// outside rename: the machine already targets it, so this is not a
    /// load of another profile and the running write stays tracked.
    pub fn follow_rename(&mut self, name: &str) {
        if let Some(seen) = self.seen.as_mut() {
            seen.name = Some(name.to_owned());
        }
        self.pending_rename = None;
    }

    /// The ids of the writes running now.
    pub fn in_flight_ids(&self) -> Vec<SaveId> {
        self.in_flight.iter().map(|job| job.id).collect()
    }

    /// The name and draft snapshot write `id` carries, while it is current.
    pub fn in_flight(&self, id: SaveId) -> Option<InFlightWrite> {
        self.in_flight
            .iter()
            .find(|job| job.id == id)
            .map(|job| InFlightWrite {
                name: job.name.clone(),
                renamed_from: job.opened_as.clone().filter(|opened| *opened != job.name),
                draft: job.draft.clone(),
            })
    }

    /// Write `id` landed; returns the draft snapshot it wrote, for the
    /// editor's `Persisted` intent, when the write is still current.
    pub fn committed(
        &mut self,
        id: SaveId,
        revision: RevisionHash,
        editor: EditorSnapshot<'_, B>,
        now: AutosaveInstant,
    ) -> (Option<(String, ProfileDraft)>, Step<B>) {
        let job = self.take_in_flight(id);
        let merged = job
            .as_ref()
            .is_some_and(|job| job.keep_mine)
            .then_some((id, &revision));
        let mut effects = self.machine.apply(
            AutosaveEvent::SaveSucceeded {
                id,
                committed_rev: revision.clone(),
            },
            now,
        );
        effects.extend(self.replay_deferred(merged, now));
        let written = job.map(|job| (job.name, job.draft));
        (written, self.finish(effects, &editor))
    }

    /// Write `id` was refused: the file now has `revision`, which the
    /// machine did not expect. Raises the conflict.
    pub fn changed_on_disk(
        &mut self,
        id: SaveId,
        revision: RevisionHash,
        editor: EditorSnapshot<'_, B>,
        now: AutosaveInstant,
    ) -> Step<B> {
        let Some(job) = self.take_in_flight(id) else {
            return Step::default();
        };
        let mut effects = self.machine.apply(
            AutosaveEvent::ExternalChange(ExternalChange {
                profile_name: Some(job.name),
                reason: ProfileChangeKind::Saved,
                revision: Some(revision),
                origin_save_id: None,
            }),
            now,
        );
        effects.extend(self.machine.apply(
            AutosaveEvent::SaveFailed {
                id,
                error: ServiceError::new(
                    crosshook_view_model::ServiceErrorKind::Cancelled,
                    "the profile changed on disk",
                ),
            },
            now,
        ));
        effects.extend(self.replay_deferred(None, now));
        self.finish(effects, &editor)
    }

    /// Write `id` failed.
    pub fn failed(
        &mut self,
        id: SaveId,
        error: ServiceError,
        editor: EditorSnapshot<'_, B>,
        now: AutosaveInstant,
    ) -> Step<B> {
        // A failed "Keep my changes" write keeps its mode: the retry replays
        // the same merge (or restores a deleted profile) again.
        if self.take_in_flight(id).is_some_and(|job| job.keep_mine) {
            self.keep_mine = true;
        }
        let mut effects = self
            .machine
            .apply(AutosaveEvent::SaveFailed { id, error }, now);
        effects.extend(self.replay_deferred(None, now));
        self.finish(effects, &editor)
    }

    fn take_in_flight(&mut self, id: SaveId) -> Option<InFlight> {
        let index = self.in_flight.iter().position(|job| job.id == id)?;
        Some(self.in_flight.remove(index))
    }

    fn remember(&mut self, editor: &EditorSnapshot<'_, B>) {
        self.seen = Some(Seen {
            name: editor.name.map(str::to_owned),
            draft: editor.draft.clone(),
            method: editor.method,
        });
    }

    fn finish(&mut self, effects: Vec<AutosaveEffect>, editor: &EditorSnapshot<'_, B>) -> Step<B> {
        let mut step = Step::default();
        for effect in effects {
            match effect {
                // The machine's `scheduled_tick` is the single source of
                // truth; read below.
                AutosaveEffect::ScheduleTick(_) => {}
                AutosaveEffect::Save(request) => {
                    if let Some(command) =
                        self.save_command(request.id, request.profile_name, editor)
                    {
                        step.saves.push(command);
                    }
                }
                AutosaveEffect::ShowConflict(details) => {
                    self.conflict = Some(details.clone());
                    step.conflict = Some(details);
                }
                AutosaveEffect::Reload { id, profile_name } => {
                    self.conflict = None;
                    self.reload = Some((id, profile_name.clone()));
                    step.reload = Some(profile_name);
                }
                AutosaveEffect::ShowStatus(status) => step.status = Some(status),
            }
        }
        step.timer = self.machine.scheduled_tick();
        step
    }

    fn save_command(
        &mut self,
        id: SaveId,
        name: String,
        editor: &EditorSnapshot<'_, B>,
    ) -> Option<SaveCommand<B>> {
        let base = editor.base?.clone();
        let draft = editor.draft.clone();
        let keep_mine = std::mem::take(&mut self.keep_mine);
        self.in_flight.push(InFlight {
            id,
            name: name.clone(),
            opened_as: editor.name.map(str::to_owned),
            draft: draft.clone(),
            keep_mine,
        });
        Some(SaveCommand {
            id,
            name,
            base,
            draft,
            expected: self.machine.base_revision().cloned(),
            keep_mine,
        })
    }
}

fn scope_of<B>(editor: &EditorSnapshot<'_, B>) -> AutosaveScope {
    AutosaveScope {
        selected_profile: editor.name.unwrap_or_default().to_owned(),
        draft_name: editor.draft.identity.name.clone(),
        profile_exists: editor.name.is_some(),
        launch_method: editor.method,
    }
}

#[cfg(test)]
mod tests;
