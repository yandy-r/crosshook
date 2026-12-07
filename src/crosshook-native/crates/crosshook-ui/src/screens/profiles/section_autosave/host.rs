//! [`SectionAutosaveHost`]: how a view drives a [`SectionAutosave`] (see `super`), and
//! the glue that turns the machine's effects into work on the view.

use std::rc::Rc;

use crosshook_view_model::profile::autosave::{
    AutosaveEffect, AutosaveEvent, AutosaveScope, AutosaveSection, AutosaveState,
    ConflictResolution, ExternalChange, ProfileChangeKind, RevisionHash, SaveId,
};
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use gpui::{App, Context};

use super::{InFlightWrite, SectionAutosave, SectionSave};

/// A view with one autosaved section. The driving methods are default methods: they feed
/// the runner's machine and apply its effects.
pub trait SectionAutosaveHost: Sized + 'static {
    /// The view's runner.
    fn autosave(&mut self) -> &mut SectionAutosave;

    /// The profile whose section the view shows now (`None` while none is shown). A write
    /// reported for another profile is dropped.
    fn autosave_profile(&self) -> Option<&str>;

    /// Stores the runner's conflict flag, whenever it changes: the view draws it.
    fn set_section_conflict(&mut self, conflict: bool, cx: &mut Context<Self>);

    /// Starts a write. The view builds its job from the section as it stands now and
    /// reports the outcome with [`Self::section_committed`],
    /// [`Self::section_changed_on_disk`] or [`Self::section_failed`].
    fn save_section(&mut self, save: SectionSave, cx: &mut Context<Self>);

    /// Re-reads the section of `profile_name` (the user chose "Reload from disk"): the
    /// view feeds the result back with [`Self::section_loaded`].
    fn reload_section(&mut self, profile_name: &str, cx: &mut Context<Self>);

    /// The writes settled: `ok` once everything is on disk, `false` when a write failed
    /// or a conflict needs the user. Runs after the [`Self::section_settle_then`]
    /// waiters.
    fn section_settled(&mut self, _ok: bool, _cx: &mut Context<Self>) {}

    /// Reports edits the view holds but has not reported yet (a valid row typed without
    /// a blur), so the settle check sees them. Runs before every settle check.
    fn section_report_pending(&mut self, _cx: &mut Context<Self>) {}

    /// The user edited `section`, which now has `revision`. Report every change once.
    fn section_edited(
        &mut self,
        section: AutosaveSection,
        revision: RevisionHash,
        cx: &mut Context<Self>,
    ) {
        let effects = {
            let runner = self.autosave();
            runner
                .machine
                .apply(AutosaveEvent::Edit { section, revision }, runner.now(cx))
        };
        run_effects(self, effects, cx);
        cx.notify();
    }

    /// The view loaded `scope`'s section at `revision`: a first load, or the answer to a
    /// reload the machine asked for.
    fn section_loaded(
        &mut self,
        scope: AutosaveScope,
        revision: RevisionHash,
        cx: &mut Context<Self>,
    ) {
        let effects = {
            let runner = self.autosave();
            runner.disk = Some(revision.clone());
            // A reload of the profile the machine asked for answers it by id.
            let reload_id = runner
                .pending_reload
                .take_if(|(_, name)| Some(name.as_str()) == Some(scope.profile_name()))
                .map(|(id, _)| id);
            runner.machine.apply(
                AutosaveEvent::Loaded {
                    scope,
                    revision,
                    reload_id,
                },
                runner.now(cx),
            )
        };
        run_effects(self, effects, cx);
    }

    /// The active profile, its draft name or the launch method changed.
    fn section_scope_changed(&mut self, scope: AutosaveScope, cx: &mut Context<Self>) {
        let effects = {
            let runner = self.autosave();
            runner
                .machine
                .apply(AutosaveEvent::ScopeChanged(scope), runner.now(cx))
        };
        run_effects(self, effects, cx);
    }

    /// A profile changed on the event bus.
    fn section_external(&mut self, change: ExternalChange, cx: &mut Context<Self>) {
        // A "Keep my changes" write comes back as its own change: hold changes until
        // it lands, so it cannot raise a conflict with itself.
        if self.autosave().in_flight.iter().any(|job| job.keep_mine) {
            self.autosave().deferred.push(change);
            return;
        }
        let effects = {
            let runner = self.autosave();
            runner
                .machine
                .apply(AutosaveEvent::ExternalChange(change), runner.now(cx))
        };
        run_effects(self, effects, cx);
    }

    /// Writes pending edits now (a profile switch, the Classic handoff).
    fn section_flush(&mut self, cx: &mut Context<Self>) {
        let effects = {
            let runner = self.autosave();
            runner.machine.apply(AutosaveEvent::Flush, runner.now(cx))
        };
        run_effects(self, effects, cx);
    }

    /// The chip's Retry.
    fn section_retry(&mut self, cx: &mut Context<Self>) {
        let effects = {
            let runner = self.autosave();
            runner
                .machine
                .apply(AutosaveEvent::RetryNow, runner.now(cx))
        };
        run_effects(self, effects, cx);
    }

    /// The user resolved the open conflict.
    fn section_resolve(&mut self, keep_mine: bool, cx: &mut Context<Self>) {
        set_conflict(self, false, cx);
        let effects = {
            let runner = self.autosave();
            runner.keep_mine = keep_mine;
            let resolution = if keep_mine {
                ConflictResolution::KeepMine
            } else {
                ConflictResolution::ReloadTheirs
            };
            runner
                .machine
                .apply(AutosaveEvent::ResolveConflict(resolution), runner.now(cx))
        };
        run_effects(self, effects, cx);
        cx.notify();
    }

    /// Flushes, then runs `then` once the writes settle (committed or definitively
    /// failed). Runs at once when nothing is pending. `then` gets `true` when every edit
    /// is on disk.
    fn section_settle_then(&mut self, then: Rc<dyn Fn(bool, &mut App)>, cx: &mut Context<Self>) {
        {
            let runner = self.autosave();
            if runner.in_flight.is_empty() && !runner.machine.is_dirty() {
                then(true, cx);
                return;
            }
            runner.waiters.push(then);
        }
        self.section_flush(cx);
        self.section_settle(cx);
    }

    /// Write `id` landed. `adopt` re-reads what was written into the view (the base, and
    /// the section unless the user edited it meanwhile). It runs only while the view still
    /// shows the write's profile, and before the machine steps: a save the machine starts
    /// right after (edits made meanwhile) uses the new base.
    fn section_committed(
        &mut self,
        id: SaveId,
        revision: RevisionHash,
        adopt: impl FnOnce(&mut Self, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) {
        let Some(job) = take_current_write(self, id) else {
            cx.notify();
            return;
        };
        adopt(self, cx);
        let effects = {
            let runner = self.autosave();
            // The file is now what this write left, whatever the machine's base: a
            // section write does not rebase the machine.
            runner.disk = Some(revision.clone());
            let now = runner.now(cx);
            let mut effects = runner.machine.apply(
                AutosaveEvent::SaveSucceeded {
                    id,
                    committed_rev: revision.clone(),
                },
                now,
            );
            let merged = job.keep_mine.then_some((id, &revision));
            effects.extend(runner.replay_deferred(merged, now));
            effects
        };
        run_effects(self, effects, cx);
        // A success can land while the machine holds a conflict (a refresh adopted
        // mid-save): the controls follow the machine, never a blanket clear.
        let conflict = matches!(
            self.autosave().machine.state(),
            AutosaveState::Conflict { .. }
        );
        set_conflict(self, conflict, cx);
        self.section_settle(cx);
        cx.notify();
    }

    /// Write `id` was refused: the file now has `revision`, which the machine did not
    /// expect. Raises the conflict.
    fn section_changed_on_disk(
        &mut self,
        id: SaveId,
        revision: RevisionHash,
        cx: &mut Context<Self>,
    ) {
        let Some(name) = take_current_write(self, id).map(|job| job.name) else {
            cx.notify();
            return;
        };
        let effects = {
            let runner = self.autosave();
            runner.disk = Some(revision.clone());
            let now = runner.now(cx);
            let mut effects = runner.machine.apply(
                AutosaveEvent::ExternalChange(ExternalChange {
                    profile_name: Some(name),
                    reason: ProfileChangeKind::Saved,
                    revision: Some(revision),
                    origin_save_id: None,
                }),
                now,
            );
            effects.extend(runner.machine.apply(
                AutosaveEvent::SaveFailed {
                    id,
                    error: ServiceError::new(
                        ServiceErrorKind::Cancelled,
                        "the profile changed on disk",
                    ),
                },
                now,
            ));
            effects.extend(runner.replay_deferred(None, now));
            effects
        };
        run_effects(self, effects, cx);
        self.section_settle(cx);
        cx.notify();
    }

    /// Write `id` failed.
    fn section_failed(&mut self, id: SaveId, error: ServiceError, cx: &mut Context<Self>) {
        let Some(job) = take_current_write(self, id) else {
            cx.notify();
            return;
        };
        // A failed "Keep my changes" write keeps its mode: the retry replays the
        // same merge (or restores a deleted profile) again.
        if job.keep_mine {
            self.autosave().keep_mine = true;
        }
        let effects = {
            let runner = self.autosave();
            let now = runner.now(cx);
            let mut effects = runner
                .machine
                .apply(AutosaveEvent::SaveFailed { id, error }, now);
            effects.extend(runner.replay_deferred(None, now));
            effects
        };
        run_effects(self, effects, cx);
        self.section_settle(cx);
        cx.notify();
    }

    /// Runs the settle waiters once no write is running and every edit is on disk, or
    /// with `false` when a write failed or a conflict needs the user.
    fn section_settle(&mut self, cx: &mut Context<Self>) {
        // An edit typed during the write must be on disk before a waiter hears `true`:
        // reported, it keeps the runner unsettled until its own write lands.
        self.section_report_pending(cx);
        let Some(ok) = self.autosave().settled() else {
            return;
        };
        for waiter in std::mem::take(&mut self.autosave().waiters) {
            waiter(ok, cx);
        }
        self.section_settled(ok, cx);
    }

    /// The view shows no profile any more: the runner forgets its machine, timer and
    /// writes (a running write still lands on disk; its result is dropped), and waiters
    /// are told the writes did not settle. Flush first to write pending edits.
    fn section_discard(&mut self, cx: &mut Context<Self>) {
        let waiters = self.autosave().discard();
        for waiter in waiters {
            waiter(false, cx);
        }
        self.set_section_conflict(false, cx);
    }

    /// The view is about to show another profile: no conflict or status of the previous
    /// one applies, so the chip is idle while the next one loads (the load then feeds
    /// [`Self::section_loaded`]). A write still running keeps its machine.
    fn section_reset(&mut self, cx: &mut Context<Self>) {
        self.autosave().reset();
        set_conflict(self, false, cx);
        cx.notify();
    }
}

/// Stores the runner's conflict flag and publishes it to the view.
fn set_conflict<V: SectionAutosaveHost>(view: &mut V, conflict: bool, cx: &mut Context<V>) {
    view.autosave().conflict = conflict;
    view.set_section_conflict(conflict, cx);
}

/// Takes write `id` off the runner, if it belongs to the profile the view shows now. A
/// completion for a profile the view switched away from is dropped: it adopts no base and
/// raises no conflict here.
fn take_current_write<V: SectionAutosaveHost>(view: &mut V, id: SaveId) -> Option<InFlightWrite> {
    let job = view.autosave().take_write(id)?;
    (view.autosave_profile() == Some(job.name.as_str())).then_some(job)
}

/// Applies the machine's effects: writes start on the view, a reload is the view's, a
/// conflict and a status change reach the view, then the timer follows the machine.
fn run_effects<V: SectionAutosaveHost>(
    view: &mut V,
    effects: Vec<AutosaveEffect>,
    cx: &mut Context<V>,
) {
    for effect in effects {
        match effect {
            // The machine's `scheduled_tick` is the single source of truth; read below.
            AutosaveEffect::ScheduleTick(_) => {}
            AutosaveEffect::Save(request) => {
                let save = view
                    .autosave()
                    .start_write(request.id, request.profile_name);
                view.save_section(save, cx);
            }
            AutosaveEffect::ShowConflict(_) => {
                set_conflict(view, true, cx);
                cx.notify();
            }
            AutosaveEffect::Reload { id, profile_name } => {
                view.autosave().pending_reload = Some((id, profile_name.clone()));
                set_conflict(view, false, cx);
                view.reload_section(&profile_name, cx);
            }
            AutosaveEffect::ShowStatus(_) => cx.notify(),
        }
    }
    sync_timer(view, cx);
}

/// Arms the runner's one one-shot task for the machine's wake-up, or drops it when the
/// machine has none.
fn sync_timer<V: SectionAutosaveHost>(view: &mut V, cx: &mut Context<V>) {
    let delay = view.autosave().scheduled_delay(cx);
    let task = delay.map(|delay| {
        cx.spawn(async move |view, cx| {
            cx.background_executor().timer(delay).await;
            view.update(cx, tick).ok();
        })
    });
    view.autosave().timer = task;
}

/// The timer fired.
fn tick<V: SectionAutosaveHost>(view: &mut V, cx: &mut Context<V>) {
    let effects = {
        let runner = view.autosave();
        runner.timer = None;
        runner.machine.apply(AutosaveEvent::Tick, runner.now(cx))
    };
    run_effects(view, effects, cx);
}
