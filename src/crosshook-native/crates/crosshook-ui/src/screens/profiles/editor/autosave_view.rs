//! The editor's autosave (M2-05): runs [`AutosaveDriver`] steps on gpui.
//!
//! - One one-shot timer, armed only while the machine has a wake-up
//!   ([`Step::timer`]); dropping the task cancels it. Nothing runs while idle.
//! - Writes go through [`ProfileAutosavePort`] on the app runtime; their
//!   outcome feeds the driver and, when current, the editor's `Persisted`.
//! - Profile changes from the bus feed the driver as external changes.
//! - The chip's status is announced through the editor's polite live region.
//! - [`ProfileEditorView::settle_then`] runs work once everything is on disk
//!   (route change, profile switch, rename, window close): it flushes, waits,
//!   and reports `false` when a write failed or a conflict is open, so the
//!   caller never drops edits silently.

use std::rc::Rc;
use std::time::{Duration, Instant};

use crosshook_view_model::profile::autosave::{
    AutosaveInstant, AutosaveStatus, AutosaveTone, ConflictResolution, ExternalChange, SaveId,
};
use crosshook_view_model::profile::editor::{EditorIntent, LoadState, OpenTarget, ProfileField};
use crosshook_view_model::ServiceError;
use crosshook_widgets::overlay::{ModalId, Overlays};
use gpui::{AnyWindowHandle, Context, Task, Window};

use super::conflict;
use super::ProfileEditorView;
use crate::bridge::{
    call, draft_revision, loaded_revision, stream, EventSource, ProfileAutosavePort, ProfileBase,
    ProfileEditorModel, SaveJob, SaveOutcome,
};
use crate::screens::profiles::autosave::{
    AutosaveDriver, EditorSnapshot, Revisions, SaveCommand, Step,
};

/// Classic `validateProfileForSave`'s message.
pub const EXECUTABLE_REQUIRED: &str = "Game executable path is required before saving a profile.";

/// Work waiting for the autosave to settle; `true` when everything is on
/// disk.
type Waiter = Box<dyn FnOnce(&mut ProfileEditorView, bool, &mut Context<ProfileEditorView>)>;

pub(super) struct AutosaveHost {
    pub(super) driver: AutosaveDriver<ProfileBase>,
    pub(super) port: Rc<dyn ProfileAutosavePort>,
    epoch: Instant,
    timer: Option<(AutosaveInstant, Task<()>)>,
    _changes: Task<()>,
    pub(super) overlays: Option<Overlays>,
    pub(super) conflict_modal: Option<ModalId>,
    waiters: Vec<Waiter>,
    /// Work waiting only for the dropped writes to finish (delete).
    idle_waiters: Vec<Waiter>,
    /// After a discard: no observation or write until the next open.
    pub(super) suspended: bool,
    /// Writes still running for a machine that was dropped.
    orphans: std::collections::HashSet<crosshook_view_model::profile::autosave::SaveId>,
}

fn snapshot(editor: &ProfileEditorModel) -> EditorSnapshot<'_, ProfileBase> {
    EditorSnapshot {
        ready: *editor.load_state() == LoadState::Ready,
        name: editor.saved_name(),
        base: editor.base(),
        draft: editor.draft(),
        method: editor.method(),
    }
}

impl ProfileEditorView {
    /// Turns autosave on: edits to a saved profile are written 350 ms after
    /// the last change, `changes` (the app's profile events) are watched for
    /// outside writes. The Save button then writes at once.
    pub fn attach_autosave(
        &mut self,
        port: impl ProfileAutosavePort,
        changes: impl EventSource<Item = ExternalChange>,
        cx: &mut Context<Self>,
    ) {
        let changes = stream(cx, changes, |view: &mut Self, change, cx| {
            view.autosave_step(cx, |driver, snap, now| driver.external(change, snap, now));
        });
        self.autosave = Some(AutosaveHost {
            driver: AutosaveDriver::new(Revisions {
                draft: draft_revision,
                loaded: loaded_revision,
            }),
            port: Rc::new(port),
            epoch: cx.background_executor().now(),
            timer: None,
            _changes: changes,
            overlays: None,
            conflict_modal: None,
            waiters: Vec::new(),
            idle_waiters: Vec::new(),
            orphans: std::collections::HashSet::new(),
            suspended: false,
        });
        self.after_update(cx);
    }

    /// The overlay host the editor shares with its window (the root view's,
    /// when embedded): the conflict dialog opens in it and the view's
    /// tooltips show through it. Every real host passes its handle.
    pub fn set_overlays(&mut self, overlays: Overlays) {
        self.overlays = Some(overlays.clone());
        if let Some(host) = self.autosave.as_mut() {
            host.overlays = Some(overlays);
        }
    }

    /// The autosave chip's status; idle without autosave.
    pub fn autosave_status(&self) -> AutosaveStatus {
        self.autosave
            .as_ref()
            .map(|host| host.driver.status().clone())
            .unwrap_or_default()
    }

    /// Whether edits are not on disk yet.
    pub fn has_unsaved_changes(&self) -> bool {
        match &self.autosave {
            Some(host) => host.driver.has_unsaved(),
            None => self.editor.is_dirty() && self.editor.saved_name().is_some(),
        }
    }

    /// Whether a conflict with the file on disk waits for the user.
    pub fn has_conflict(&self) -> bool {
        self.conflict_details.is_some()
            || self
                .autosave
                .as_ref()
                .is_some_and(|host| host.driver.conflict().is_some())
    }

    /// Whether the autosave timer is armed (tests: no timer while idle).
    pub fn autosave_timer_armed(&self) -> bool {
        self.autosave
            .as_ref()
            .is_some_and(|host| host.timer.is_some())
    }

    /// Writes pending edits now.
    pub fn flush(&mut self, cx: &mut Context<Self>) {
        self.autosave_step(cx, super::super::autosave::AutosaveDriver::flush);
    }

    /// The chip's Retry.
    pub fn retry_autosave(&mut self, cx: &mut Context<Self>) {
        self.autosave_step(cx, super::super::autosave::AutosaveDriver::retry);
    }

    /// Resolves the open conflict.
    pub fn resolve_conflict(&mut self, resolution: ConflictResolution, cx: &mut Context<Self>) {
        self.autosave_step(cx, |driver, snap, now| {
            driver.resolve(resolution, snap, now)
        });
    }

    /// Runs `then` once every edit is on disk: at once when nothing is
    /// pending, otherwise after a flush lands. `then` gets `false` (and the
    /// edits stay in the editor) when the write fails or a conflict opens.
    pub fn settle_then(
        &mut self,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, bool, &mut Context<Self>) + 'static,
    ) {
        if !self.has_unsaved_changes() {
            then(self, true, cx);
            return;
        }
        match self.autosave.as_mut() {
            Some(host) => host.waiters.push(Box::new(then)),
            None => {
                then(self, false, cx);
                return;
            }
        }
        self.flush(cx);
    }

    /// Drops pending edits and the open conflict, then runs `then` once no
    /// write is running, so nothing writes the profile again behind a
    /// delete. Autosave restarts with the next profile the editor opens.
    pub fn discard_autosave_then(
        &mut self,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
    ) {
        let Some(host) = self.autosave.as_mut() else {
            then(self, cx);
            return;
        };
        let waiters = std::mem::take(&mut host.waiters);
        host.timer = None;
        if let (Some(overlays), Some(id)) = (host.overlays.clone(), host.conflict_modal.take()) {
            overlays.close(id, cx);
        }
        self.conflict_details = None;
        // Drop the machine now, so nothing it holds is written again; the
        // writes already running are only waited for.
        let running = host.driver.in_flight_ids();
        host.driver = AutosaveDriver::new(Revisions {
            draft: draft_revision,
            loaded: loaded_revision,
        });
        host.orphans.extend(running);
        // Nothing is observed or written until the host opens a profile.
        host.suspended = true;
        // Work waiting for those edits to land is told they will not.
        for waiter in waiters {
            waiter(self, false, cx);
        }
        cx.notify();
        let Some(host) = self.autosave.as_mut() else {
            return;
        };
        let waiter: Waiter = Box::new(move |view, _, cx| then(view, cx));
        if host.orphans.is_empty() {
            waiter(self, true, cx);
        } else {
            host.idle_waiters.push(waiter);
        }
    }

    /// Whether Save on a saved profile goes through the autosave (not while
    /// a new profile's first save waits for its re-read).
    pub(super) fn autosave_owns_save(&self) -> bool {
        self.editor.saved_name().is_some()
            && self
                .autosave
                .as_ref()
                .is_some_and(|host| !host.driver.awaiting_first_reload())
    }

    /// Whether an autosave write is running.
    pub fn is_autosaving(&self) -> bool {
        self.autosave
            .as_ref()
            .is_some_and(|host| host.driver.is_saving())
    }

    /// Opens `target` after writing pending edits; stays on the current
    /// profile when they cannot be written (Classic `selectCard`).
    pub fn open_after_save(&mut self, target: OpenTarget, cx: &mut Context<Self>) {
        self.settle_then(cx, move |view, saved, cx| {
            if saved {
                view.open(target, cx);
            }
        });
    }

    /// Keeps `window` open until pending edits are written, then closes it.
    /// A failed write or a conflict keeps it open with the edits shown.
    pub fn guard_window_close(&self, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.weak_entity();
        let handle: AnyWindowHandle = window.window_handle();
        window.on_window_should_close(cx, move |_, cx| {
            let Some(view) = view.upgrade() else {
                return true;
            };
            if !view.read(cx).has_unsaved_changes() {
                return true;
            }
            tracing::info!("profile editor: window close waits for pending edits");
            view.update(cx, |view, cx| {
                view.settle_then(cx, move |_, saved, cx| {
                    if saved {
                        handle
                            .update(cx, |_, window, _| window.remove_window())
                            .ok();
                    }
                });
            });
            false
        });
    }

    /// Feeds the editor's state to the driver after every editor update.
    pub(super) fn after_update(&mut self, cx: &mut Context<Self>) {
        self.observe_art_load();
        self.sync_suggestions(cx);
        self.autosave_step(cx, super::super::autosave::AutosaveDriver::observe);
    }

    fn now(&self, cx: &Context<Self>) -> AutosaveInstant {
        let epoch = self
            .autosave
            .as_ref()
            .map_or_else(Instant::now, |h| h.epoch);
        let elapsed = cx
            .background_executor()
            .now()
            .saturating_duration_since(epoch);
        AutosaveInstant::from_millis(u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX))
    }

    /// Runs one driver call against the current editor and applies its step.
    fn autosave_step(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(
            &mut AutosaveDriver<ProfileBase>,
            EditorSnapshot<'_, ProfileBase>,
            AutosaveInstant,
        ) -> Step<ProfileBase>,
    ) {
        let now = self.now(cx);
        let Some(host) = self.autosave.as_mut() else {
            return;
        };
        if host.suspended {
            return;
        }
        let step = f(&mut host.driver, snapshot(&self.editor), now);
        self.apply_step(step, cx);
    }

    fn apply_step(&mut self, step: Step<ProfileBase>, cx: &mut Context<Self>) {
        let Step {
            saves,
            reload,
            conflict,
            status,
            timer,
        } = step;
        self.sync_timer(timer, cx);
        if let Some(status) = status {
            self.announce_status(&status, cx);
            cx.notify();
        }
        for save in saves {
            self.start_write(save, cx);
        }
        if let Some(details) = conflict {
            conflict::open(self, details, cx);
        }
        if let Some(name) = reload {
            self.open(OpenTarget::Existing(name), cx);
        }
        self.wake_waiters(cx);
    }

    fn sync_timer(&mut self, at: Option<AutosaveInstant>, cx: &mut Context<Self>) {
        let now = self.now(cx);
        let Some(host) = self.autosave.as_mut() else {
            return;
        };
        match at {
            None => host.timer = None,
            Some(at) if host.timer.as_ref().is_some_and(|(armed, _)| *armed == at) => {}
            Some(at) => {
                let delay = Duration::from_millis(at.as_millis().saturating_sub(now.as_millis()));
                let task = cx.spawn(async move |view, cx| {
                    cx.background_executor().timer(delay).await;
                    view.update(cx, |view, cx| {
                        if let Some(host) = view.autosave.as_mut() {
                            host.timer = None;
                        }
                        view.autosave_step(cx, super::super::autosave::AutosaveDriver::tick);
                    })
                    .ok();
                });
                host.timer = Some((at, task));
            }
        }
    }

    fn start_write(&mut self, save: SaveCommand<ProfileBase>, cx: &mut Context<Self>) {
        // Classic `persistProfileDraft` refuses a draft that fails its save
        // checks; the chip shows why and the next edit tries again.
        if let Some((field, message)) = self.editor.draft_errors().first().copied() {
            let id = save.id;
            let message = if field == ProfileField::ExecutablePath {
                EXECUTABLE_REQUIRED.to_owned()
            } else {
                format!("{}: {message}", field.label())
            };
            let error = ServiceError::validation(field.id(), message);
            self.autosave_step(cx, |driver, snap, now| driver.failed(id, error, snap, now));
            return;
        }
        let Some(host) = self.autosave.as_ref() else {
            return;
        };
        let SaveCommand {
            id,
            name,
            base,
            draft,
            expected,
            keep_mine,
        } = save;
        let write = host.port.save(SaveJob {
            origin: id.into(),
            name,
            base,
            draft,
            expected,
            keep_mine,
        });
        call(cx, write, move |view: &mut Self, outcome, cx| {
            if view.finish_orphan(id, cx) {
                return;
            }
            match outcome {
                SaveOutcome::Committed { loaded, revision } => {
                    // Adopt the write first, so a save the machine starts
                    // right after (edits made meanwhile) uses the new base.
                    let written = view
                        .autosave
                        .as_ref()
                        .and_then(|host| host.driver.in_flight(id));
                    if let Some(write) = written {
                        if write.renamed_from.is_some() {
                            if let Some(host) = view.autosave.as_mut() {
                                host.driver.follow_rename(&write.name);
                            }
                        }
                        view.send(
                            EditorIntent::Persisted {
                                name: write.name,
                                renamed_from: write.renamed_from,
                                saved: Box::new(write.draft),
                                loaded,
                            },
                            cx,
                        );
                    }
                    view.autosave_step(cx, |driver, snap, now| {
                        driver.committed(id, revision, snap, now).1
                    });
                }
                SaveOutcome::ChangedOnDisk { revision } => {
                    view.autosave_step(cx, |driver, snap, now| {
                        driver.changed_on_disk(id, revision, snap, now)
                    });
                }
                SaveOutcome::Failed(error) => {
                    view.autosave_step(cx, |driver, snap, now| driver.failed(id, error, snap, now));
                }
            }
        })
        .detach();
    }

    /// Whether `id` was a write of a dropped machine; runs the delete
    /// waiting on it once the last one finished.
    fn finish_orphan(&mut self, id: SaveId, cx: &mut Context<Self>) -> bool {
        let Some(host) = self.autosave.as_mut() else {
            return false;
        };
        if !host.orphans.remove(&id) {
            return false;
        }
        if host.orphans.is_empty() {
            for waiter in std::mem::take(&mut host.idle_waiters) {
                waiter(self, true, cx);
            }
        }
        true
    }

    fn announce_status(&mut self, status: &AutosaveStatus, cx: &mut Context<Self>) {
        if status.tone == AutosaveTone::Idle {
            return;
        }
        let message = match &status.detail {
            Some(detail) if status.tone == AutosaveTone::Error => {
                format!("{}: {detail}", status.label)
            }
            _ => status.label.to_owned(),
        };
        self.announcer.polite(&message, cx);
    }

    /// Answers waiters once nothing is pending, or with `false` when a
    /// write failed or a conflict needs the user.
    fn wake_waiters(&mut self, cx: &mut Context<Self>) {
        let Some(host) = self.autosave.as_mut() else {
            return;
        };
        if host.driver.is_saving() || host.waiters.is_empty() {
            return;
        }
        if host.waiters.is_empty() {
            return;
        }
        let saved = !host.driver.has_unsaved();
        let blocked = matches!(
            host.driver.status().tone,
            AutosaveTone::Error | AutosaveTone::Warning
        ) || host.driver.conflict().is_some();
        if !saved && !blocked {
            return;
        }
        for waiter in std::mem::take(&mut host.waiters) {
            waiter(self, saved, cx);
        }
    }
}
