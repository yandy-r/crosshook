//! [`PrefsWriter`]: the one background task that saves the UI's settings changes.
//!
//! Every preference the UI persists after the UI thread moves on goes through it: the shell
//! layout (`[ui].sidebar_collapsed`, `inspector_width`, `console_drawer_height`), the main
//! window's size, the command palette's recency, resizable panes (`[ui.panes.<pane_id>]`), the
//! last-used profile and the Settings page's section patches.
//!
//! Saves merge into one pending [`PrefsBatch`] (the newest value of each field wins; panes merge
//! per id) and wake the task. It waits until no save arrived for [`PREFS_WRITE_DEBOUNCE`] (each
//! save restarts the wait), then writes the whole batch in one settings update, so a drag resize,
//! a held arrow key or a burst of Settings edits costs one write after it stops. Writes never
//! overlap, so an older batch cannot land after a newer one.
//!
//! A failed write is logged; the session keeps its values until exit. [`PrefsWriter::flush`]
//! writes what is pending at once and resolves when that write was attempted: the exit path
//! awaits it with a time limit ([`super::ui_flush`]), so a save still inside the debounce window
//! when the app quits or restarts still reaches `settings.toml`. When the last [`PrefsWriter`] is
//! dropped the task also writes what is still pending, without anyone waiting.

use std::collections::BTreeMap;
use std::future::Future;
use std::mem;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use crosshook_app::services::SettingsService;
use crosshook_core::settings::{
    clamp_window_height, clamp_window_width, is_valid_pane_id, AppSettingsData,
};
use crosshook_view_model::settings::SettingsPatch;
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use tokio::sync::{mpsc, oneshot, watch};

use super::layout_prefs::WindowSize;
use super::pane_prefs::{merge_batch, PaneState};
use super::runtime;
use super::settings::apply_patch;
use crate::shell::LayoutPrefs;

/// How long the writer waits after the newest save before it writes.
pub(super) const PREFS_WRITE_DEBOUNCE: Duration = Duration::from_millis(300);

/// Every change queued and not yet written; the newest value of each field wins.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct PrefsBatch {
    pub layout: Option<LayoutPrefs>,
    pub window_size: Option<WindowSize>,
    pub palette_recent: Option<Vec<String>>,
    pub panes: BTreeMap<String, PaneState>,
    pub last_used_profile: Option<String>,
    pub settings: Option<SettingsPatch>,
}

impl PrefsBatch {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Applies every change except the last-used profile, which needs the profile check of
    /// `SettingsService::record_last_used_profile`.
    fn apply(self, data: &mut AppSettingsData) {
        if let Some(layout) = self.layout {
            data.ui.sidebar_collapsed = layout.sidebar_collapsed;
            data.ui.inspector_width = layout.inspector_width;
            data.ui.console_drawer_height = layout.console_drawer_height;
        }
        if let Some(size) = self.window_size {
            data.ui.window_width = Some(clamp_window_width(size.width));
            data.ui.window_height = Some(clamp_window_height(size.height));
        }
        if let Some(recent) = self.palette_recent {
            data.ui.palette_recent = recent;
        }
        if !self.panes.is_empty() {
            merge_batch(&mut data.ui.panes, self.panes);
        }
        if let Some(patch) = &self.settings {
            apply_patch(data, patch);
        }
    }
}

/// The future one batch write returns.
pub(super) type WriteFuture = Pin<Box<dyn Future<Output = Result<(), ServiceError>> + Send>>;

/// Writes one batch. Production writes through [`SettingsService`]; tests inject a fake.
pub(super) type WriteBatch = Arc<dyn Fn(PrefsBatch) -> WriteFuture + Send + Sync>;

type Reply = oneshot::Sender<Result<(), ServiceError>>;

#[derive(Default)]
struct State {
    /// Every pane's newest value this session: startup values plus saves.
    panes: BTreeMap<String, PaneState>,
    /// Saves not yet handed to the writer task.
    pending: PrefsBatch,
    /// Settings page saves waiting for the write that covers their patch.
    replies: Vec<Reply>,
    /// The writer task ended: no write will answer a Settings page save.
    closed: bool,
}

/// Persists the UI's settings changes from the UI thread without blocking it. Cheap to clone.
#[derive(Clone)]
pub struct PrefsWriter {
    state: Arc<Mutex<State>>,
    wake: watch::Sender<()>,
    flushes: mpsc::UnboundedSender<oneshot::Sender<()>>,
}

impl PrefsWriter {
    /// Starts the writer task on `handle` with the panes read at startup, writing through
    /// `settings` [`PREFS_WRITE_DEBOUNCE`] after the newest save.
    pub(super) fn spawn(
        settings: SettingsService,
        handle: &tokio::runtime::Handle,
        startup_panes: BTreeMap<String, PaneState>,
    ) -> Self {
        Self::spawn_with(
            settings_write(settings),
            handle,
            startup_panes,
            PREFS_WRITE_DEBOUNCE,
        )
    }

    /// Starts the writer task with an injected `write` and `debounce`. The task ends when every
    /// [`PrefsWriter`] is dropped, after writing what is still pending without waiting.
    pub(super) fn spawn_with(
        write: WriteBatch,
        handle: &tokio::runtime::Handle,
        startup_panes: BTreeMap<String, PaneState>,
        debounce: Duration,
    ) -> Self {
        let state = Arc::new(Mutex::new(State {
            panes: startup_panes,
            ..State::default()
        }));
        let (wake, woken) = watch::channel(());
        let (flushes, flush_queue) = mpsc::unbounded_channel();
        handle.spawn(run_writer(
            Arc::clone(&state),
            woken,
            flush_queue,
            write,
            debounce,
        ));
        Self {
            state,
            wake,
            flushes,
        }
    }

    /// Queues the shell layout, replacing any layout not yet written.
    pub fn save_layout(&self, layout: LayoutPrefs) {
        self.queue(|pending| pending.layout = Some(layout));
    }

    /// Queues the main window's size, replacing any size not yet written. A drag resize reports
    /// every step; the debounce writes only where it ends.
    pub fn save_window_size(&self, size: WindowSize) {
        self.queue(|pending| pending.window_size = Some(size));
    }

    /// Queues the command palette's recency (known command ids, most recent first).
    pub fn save_palette(&self, recent: Vec<String>) {
        self.queue(|pending| pending.palette_recent = Some(recent));
    }

    /// The pane's newest value this session, or `None` when it was never saved (use the
    /// split's default).
    pub fn pane(&self, pane_id: &str) -> Option<PaneState> {
        lock(&self.state).panes.get(pane_id).copied()
    }

    /// Queues `state` for `pane_id`, replacing any value for that pane not yet written. An id
    /// outside `[a-z0-9_.-]{1,64}` applies for the session but is never written.
    pub fn save_pane(&self, pane_id: impl Into<String>, state: PaneState) {
        let pane_id = pane_id.into();
        let valid = is_valid_pane_id(&pane_id);
        {
            let mut shared = lock(&self.state);
            shared.panes.insert(pane_id.clone(), state);
            if valid {
                shared.pending.panes.insert(pane_id, state);
            }
        }
        if valid {
            self.wake.send_replace(());
        } else {
            tracing::warn!(
                reason = "invalid_pane_id",
                "pane size applies until exit but is not saved"
            );
        }
    }

    /// Queues the selected profile as the last-used one. Only the newest selection is written,
    /// and only if that profile can still be loaded then.
    pub(super) fn record_last_used_profile(&self, name: String) {
        self.queue(|pending| pending.last_used_profile = Some(name));
    }

    /// Queues a Settings page section patch, merged over any patch not yet written (the newest
    /// value of each field wins). Resolves once the write that covers it was attempted, or with
    /// a cancelled error when the writer is gone (shutdown).
    pub(super) fn save_settings(
        &self,
        patch: SettingsPatch,
    ) -> impl Future<Output = Result<(), ServiceError>> + Send + 'static {
        let answer = {
            let mut state = lock(&self.state);
            (!state.closed).then(|| {
                match &mut state.pending.settings {
                    Some(pending) => pending.merge(patch),
                    None => state.pending.settings = Some(patch),
                }
                let (reply, answer) = oneshot::channel();
                state.replies.push(reply);
                answer
            })
        };
        self.wake.send_replace(());
        async move {
            match answer {
                Some(answer) => answer.await.unwrap_or_else(|_| Err(shutting_down())),
                None => Err(shutting_down()),
            }
        }
    }

    /// Writes everything pending now, skipping the debounce wait, and resolves once that write
    /// was attempted (a failure is logged). Resolves at once when nothing is pending or the
    /// writer task is gone. Unbounded: the exit path wraps it in a time limit.
    pub(super) fn flush(&self) -> impl Future<Output = ()> + Send + 'static {
        let (ack, done) = oneshot::channel();
        let queued = self.flushes.send(ack).is_ok();
        async move {
            if queued {
                let _ = done.await;
            }
        }
    }

    fn queue(&self, change: impl FnOnce(&mut PrefsBatch)) {
        change(&mut lock(&self.state).pending);
        self.wake.send_replace(());
    }
}

/// Marks the writer closed and drops the waiting Settings page replies when the task ends,
/// however it ends (a runtime shut down drops the task mid-wait), so no caller waits for a write
/// that will never run.
struct AnswerOnExit(Arc<Mutex<State>>);

impl Drop for AnswerOnExit {
    fn drop(&mut self) {
        let mut state = lock(&self.0);
        state.closed = true;
        state.replies.clear();
    }
}

/// The writer task: per burst of saves, wait for a quiet `debounce`, then write the batch. A
/// flush request cuts the wait short and is answered after the write.
async fn run_writer(
    state: Arc<Mutex<State>>,
    mut woken: watch::Receiver<()>,
    mut flushes: mpsc::UnboundedReceiver<oneshot::Sender<()>>,
    write: WriteBatch,
    debounce: Duration,
) {
    let _answer_on_exit = AnswerOnExit(Arc::clone(&state));
    let mut open = true;
    while open {
        let mut acks = Vec::new();
        tokio::select! {
            changed = woken.changed() => {
                if changed.is_err() {
                    break;
                }
                // Each save during the wait restarts it; a flush or the last writer dropped
                // ends it early.
                loop {
                    woken.borrow_and_update();
                    tokio::select! {
                        changed = tokio::time::timeout(debounce, woken.changed()) => match changed {
                            Ok(Ok(())) => {}
                            Ok(Err(_closed)) => {
                                open = false;
                                break;
                            }
                            Err(_quiet) => break,
                        },
                        Some(ack) = flushes.recv() => {
                            acks.push(ack);
                            break;
                        }
                    }
                }
            }
            Some(ack) = flushes.recv() => acks.push(ack),
        }
        write_pending(&state, &write).await;
        for ack in acks {
            let _ = ack.send(());
        }
    }
    // Every writer is gone: write a save that raced the close.
    write_pending(&state, &write).await;
}

async fn write_pending(state: &Mutex<State>, write: &WriteBatch) {
    let (batch, replies) = {
        let mut state = lock(state);
        (mem::take(&mut state.pending), mem::take(&mut state.replies))
    };
    if batch.is_empty() {
        return;
    }
    let result = write(batch).await;
    match &result {
        Ok(()) => tracing::debug!("UI settings saved"),
        Err(error) => {
            tracing::warn!(%error, "UI settings could not be saved; they apply until exit");
        }
    }
    for reply in replies {
        let _ = reply.send(result.clone());
    }
}

/// The state is plain data: a panic elsewhere cannot leave it inconsistent.
fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

fn shutting_down() -> ServiceError {
    ServiceError::new(ServiceErrorKind::Cancelled, "CrossHook is shutting down")
}

/// Writes each batch through `settings`: one update for every change, then the last-used
/// profile through its own checked update.
fn settings_write(settings: SettingsService) -> WriteBatch {
    Arc::new(move |batch| {
        let settings = settings.clone();
        Box::pin(async move { write_settings(&settings, batch).await })
    })
}

async fn write_settings(settings: &SettingsService, batch: PrefsBatch) -> Result<(), ServiceError> {
    runtime::assert_off_ui_thread();
    let mut batch = batch;
    let last_used_profile = batch.last_used_profile.take();
    let result = if batch.is_empty() {
        Ok(())
    } else {
        settings
            .update(move |data| batch.apply(data))
            .await
            .map(drop)
            .map_err(ServiceError::from)
    };
    if let Some(name) = last_used_profile {
        if let Err(error) = settings.record_last_used_profile(name).await {
            tracing::warn!(%error, "last-used profile could not be saved");
        }
    }
    result
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)] // waits on the async writer, never on a UI thread
mod tests;
