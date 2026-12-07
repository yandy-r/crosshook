//! [`SectionAutosave`]: the gpui-side runner of the M2-12 autosave machine
//! (`crosshook_view_model::profile::autosave::ProfileAutosave`) for a view that
//! edits one section of a saved profile (the Hero Trainer tab, and the Environment
//! and Command Arguments sub-tabs). The view keeps its draft and runs its write;
//! the runner keeps the machine, the single debounce timer, the writes in flight,
//! the conflict flag and the work waiting for the writes to settle.
//!
//! The view implements [`SectionAutosaveHost`]: it starts every write the machine
//! asks for ([`SectionAutosaveHost::save_section`]) and reports the outcome back
//! ([`SectionAutosaveHost::section_committed`],
//! [`SectionAutosaveHost::section_changed_on_disk`],
//! [`SectionAutosaveHost::section_failed`]), and re-reads the section when the
//! machine asks for a reload. The methods that drive the machine are the trait's
//! default methods rather than the runner's own: a write needs the view, while the
//! runner is borrowed from it.
//!
//! - **Timer.** At most one one-shot task, armed only while the machine has a
//!   wake-up ([`SectionAutosave::timer_armed`]). Nothing runs while idle.
//! - **Conflict.** The runner keeps the flag and publishes every change to the view
//!   ([`SectionAutosaveHost::set_section_conflict`]).
//! - **Expected revision.** Every write expects the file as the runner last saw it
//!   ([`SectionAutosave::base_revision`]): the last load fed to the machine or the
//!   last own committed write. The machine rebases only on full-profile saves, so a
//!   dedicated section write (Optimizations, Gamescope, MangoHud, Command
//!   Arguments) would otherwise leave the next write expecting the file from before
//!   it, and that write would be refused as an outside change.
//! - **Settling.** [`SectionAutosaveHost::section_settle_then`] runs its work once
//!   every edit is on disk, or with `false` when a write failed or a conflict needs
//!   the user, so a caller never drops edits silently.
//!
//! All state here is runtime-only.

use std::rc::Rc;
use std::time::{Duration, Instant};

use crosshook_view_model::profile::autosave::{
    uncovered_after_keep_mine, AutosaveEffect, AutosaveEvent, AutosaveInstant, AutosavePolicy,
    AutosaveScope, AutosaveState, AutosaveStatus, AutosaveTone, ExternalChange, ProfileAutosave,
    ReloadId, RevisionHash, SaveId,
};
use gpui::{App, Task};

mod host;
#[cfg(test)]
mod tests;

pub use host::SectionAutosaveHost;

/// A write the machine asked the view to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionSave {
    /// Echo in the outcome.
    pub id: SaveId,
    /// Saved profile name (trimmed).
    pub profile_name: String,
    /// The revision the file must still have; `None` skips the check.
    pub expected: Option<RevisionHash>,
    /// Replay the edits onto the file as it is now ("Keep my changes").
    pub keep_mine: bool,
}

/// A write the view started and has not reported.
#[derive(Debug)]
struct InFlightWrite {
    id: SaveId,
    name: String,
    keep_mine: bool,
}

/// The autosave runner of a [`SectionAutosaveHost`]. See the module docs.
pub struct SectionAutosave {
    machine: ProfileAutosave,
    /// The file's revision as last loaded or written by this runner.
    disk: Option<RevisionHash>,
    policy: AutosavePolicy,
    epoch: Instant,
    timer: Option<Task<()>>,
    in_flight: Vec<InFlightWrite>,
    /// The next write replays the edits onto the file as it is now ("Keep my changes").
    keep_mine: bool,
    conflict: bool,
    /// The reload the machine asked for, until the view reports the load.
    pending_reload: Option<(ReloadId, String)>,
    /// Bus changes that arrived while a "Keep my changes" write ran.
    deferred: Vec<ExternalChange>,
    /// Work waiting for the writes to settle; `true` once everything is on disk.
    waiters: Vec<Rc<dyn Fn(bool, &mut App)>>,
}

impl SectionAutosave {
    /// An idle runner with `policy` (Classic's timings are [`AutosavePolicy::default`]).
    pub fn new(policy: AutosavePolicy, cx: &App) -> Self {
        Self {
            machine: ProfileAutosave::with_policy(AutosaveScope::default(), None, policy.clone()),
            disk: None,
            policy,
            epoch: cx.background_executor().now(),
            timer: None,
            in_flight: Vec::new(),
            keep_mine: false,
            conflict: false,
            pending_reload: None,
            deferred: Vec::new(),
            waiters: Vec::new(),
        }
    }

    /// The chip's status.
    pub fn status(&self) -> &AutosaveStatus {
        self.machine.status()
    }

    /// The machine's state.
    pub fn state(&self) -> &AutosaveState {
        self.machine.state()
    }

    /// Whether an open conflict waits for the user.
    pub fn conflict(&self) -> bool {
        self.conflict
    }

    /// Whether edits are not yet on disk (dirty, saving, failed or in conflict).
    pub fn has_unsaved(&self) -> bool {
        self.machine.is_dirty()
    }

    /// Whether a write is running.
    pub fn is_saving(&self) -> bool {
        !self.in_flight.is_empty()
    }

    /// Revision of the file as the runner last saw it (a load or its own committed
    /// write), once one was loaded: what the next write expects.
    pub fn base_revision(&self) -> Option<&RevisionHash> {
        self.disk.as_ref()
    }

    /// Whether the debounce (or saved-hold) timer is armed: tests check that it is not
    /// while idle.
    pub fn timer_armed(&self) -> bool {
        self.timer.is_some()
    }

    fn now(&self, cx: &App) -> AutosaveInstant {
        let elapsed = cx
            .background_executor()
            .now()
            .saturating_duration_since(self.epoch);
        AutosaveInstant::from_millis(u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX))
    }

    fn scheduled_delay(&self, cx: &App) -> Option<Duration> {
        let at = self.machine.scheduled_tick()?;
        Some(Duration::from_millis(
            at.as_millis().saturating_sub(self.now(cx).as_millis()),
        ))
    }

    /// Records the write the machine asked for and hands the view what it needs to run it.
    fn start_write(&mut self, id: SaveId, profile_name: String) -> SectionSave {
        let keep_mine = std::mem::take(&mut self.keep_mine);
        self.in_flight.push(InFlightWrite {
            id,
            name: profile_name.clone(),
            keep_mine,
        });
        SectionSave {
            id,
            profile_name,
            expected: self.disk.clone(),
            keep_mine,
        }
    }

    /// Forgets everything: a fresh machine, no timer, no writes tracked (a write still
    /// running lands on disk, but its result is dropped). Returns the settle waiters, which
    /// the host resolves as not settled.
    fn discard(&mut self) -> Vec<Rc<dyn Fn(bool, &mut App)>> {
        self.machine =
            ProfileAutosave::with_policy(AutosaveScope::default(), None, self.policy.clone());
        self.disk = None;
        self.timer = None;
        self.in_flight.clear();
        self.keep_mine = false;
        self.conflict = false;
        self.pending_reload = None;
        self.deferred.clear();
        std::mem::take(&mut self.waiters)
    }

    /// The view moves to another profile: unless a write still runs, a fresh machine
    /// starts, so the previous profile's status (a "Saved automatically" hold) does not
    /// show while the next one loads. Waiters are kept.
    fn reset(&mut self) {
        if !self.in_flight.is_empty() {
            return;
        }
        self.machine =
            ProfileAutosave::with_policy(AutosaveScope::default(), None, self.policy.clone());
        self.disk = None;
        self.timer = None;
        self.keep_mine = false;
        self.pending_reload = None;
        self.deferred.clear();
    }

    fn take_write(&mut self, id: SaveId) -> Option<InFlightWrite> {
        let index = self.in_flight.iter().position(|job| job.id == id)?;
        Some(self.in_flight.remove(index))
    }

    /// `Some(true)` once every edit is on disk, `Some(false)` when a write failed or a
    /// conflict needs the user, `None` while a write runs or edits are still pending.
    fn settled(&self) -> Option<bool> {
        if !self.in_flight.is_empty() {
            return None;
        }
        let failed = self.conflict || self.machine.status().tone == AutosaveTone::Error;
        let dirty = self.machine.is_dirty();
        (!dirty || failed).then_some(!dirty)
    }

    /// Replays bus changes deferred behind a "Keep my changes" write, once none runs.
    /// `merged` names that write and the revision it left when it just landed: the
    /// changes its merge already holds are skipped (YAN-2825).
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
        deferred
            .into_iter()
            .flat_map(|change| {
                self.machine
                    .apply(AutosaveEvent::ExternalChange(change), now)
            })
            .collect()
    }
}
