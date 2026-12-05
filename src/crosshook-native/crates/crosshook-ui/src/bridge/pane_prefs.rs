//! Saved resizable panes (`[ui.panes.<pane_id>] = { size, collapsed }`): read with the other
//! `[ui]` preferences in Phase A, written back through the settings service on tokio.
//!
//! The shell's inspector and console drawer are not panes here: they keep
//! `[ui].inspector_width` / `console_drawer_height` through [`super::LayoutWriter`].
//!
//! Writes are debounced and coalesced: [`PaneWriter::save`] merges into a pending map (newest
//! value per pane) and wakes one writer task. The task waits until no save has arrived for
//! [`PANE_WRITE_DEBOUNCE`] (each save restarts the wait), then writes the whole map in a single
//! settings update. A held arrow key or a burst of gestures therefore costs one write after it
//! stops. Hosts save only committed changes (drag end, keyboard step), never every drag frame.
//!
//! Each write updates only `size` and `collapsed` of an existing entry, so keys a later build
//! added to it are kept. A new pane is not added once [`UI_PANES_MAX`] entries are saved
//! (warned, without ids or values). A failed write is logged. Either way the session keeps its
//! in-memory sizes ([`PaneWriter::get`]) until exit.
//!
//! [`PaneWriter::flush`] writes what is pending at once and resolves when that write was
//! attempted; the app's exit path awaits it with a time limit, so a save still inside the
//! debounce window when the app quits still reaches `settings.toml`. When the last
//! [`PaneWriter`] is dropped the task also writes what is still pending, without anyone waiting.

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use crosshook_app::services::SettingsService;
use crosshook_core::settings::{
    clamp_pane_size, is_valid_pane_id, AppSettingsData, PanePrefs, UI_PANES_MAX,
};
use tokio::sync::{mpsc, oneshot, watch};

use super::runtime;

/// How long the writer waits after the newest save before it writes.
pub(super) const PANE_WRITE_DEBOUNCE: Duration = Duration::from_millis(300);

/// A pane's saved size and collapsed state; the UI-owned mirror of the settings entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaneState {
    /// Size along the split axis, in logical pixels.
    pub size: u32,
    /// Whether the pane is collapsed.
    pub collapsed: bool,
}

impl From<&PanePrefs> for PaneState {
    fn from(prefs: &PanePrefs) -> Self {
        Self {
            size: prefs.size,
            collapsed: prefs.collapsed,
        }
    }
}

/// The saved panes in `settings` (already validated and clamped when settings load).
pub(super) fn pane_prefs(settings: &AppSettingsData) -> BTreeMap<String, PaneState> {
    settings
        .ui
        .panes
        .iter()
        .map(|(id, prefs)| (id.clone(), PaneState::from(prefs)))
        .collect()
}

/// Merges `batch` into the saved panes: an existing entry gets the new `size` and `collapsed`
/// (its other keys stay), a new id is added only while fewer than [`UI_PANES_MAX`] are saved.
/// Returns how many new ids were refused.
pub(super) fn merge_batch(
    panes: &mut BTreeMap<String, PanePrefs>,
    batch: BTreeMap<String, PaneState>,
) -> usize {
    let mut refused = 0;
    for (id, state) in batch {
        let size = clamp_pane_size(state.size);
        if let Some(entry) = panes.get_mut(&id) {
            entry.size = size;
            entry.collapsed = state.collapsed;
        } else if panes.len() < UI_PANES_MAX {
            panes.insert(id, PanePrefs::new(size, state.collapsed));
        } else {
            refused += 1;
        }
    }
    if refused != 0 {
        tracing::warn!(
            refused,
            limit = UI_PANES_MAX,
            "saved pane limit reached; new pane sizes apply until exit but are not saved"
        );
    }
    refused
}

/// The future one batch write returns: `Err` carries a log-safe message.
pub(super) type WriteFuture = Pin<Box<dyn Future<Output = Result<(), String>> + Send>>;

/// Writes one batch of pane changes. Production writes through [`SettingsService`]; tests inject
/// a counting fake.
pub(super) type WriteBatch = Arc<dyn Fn(BTreeMap<String, PaneState>) -> WriteFuture + Send + Sync>;

#[derive(Default)]
struct Panes {
    /// Every pane's newest value this session: startup values plus saves.
    current: BTreeMap<String, PaneState>,
    /// Saves not yet handed to the writer task.
    pending: BTreeMap<String, PaneState>,
}

/// Persists pane changes from the UI thread without blocking it. Cheap to clone.
#[derive(Clone)]
pub struct PaneWriter {
    panes: Arc<Mutex<Panes>>,
    wake: watch::Sender<()>,
    flushes: mpsc::UnboundedSender<oneshot::Sender<()>>,
}

impl PaneWriter {
    /// Starts the writer task on `handle` with the panes read at startup, writing through
    /// `settings` [`PANE_WRITE_DEBOUNCE`] after the newest save.
    pub(super) fn spawn(
        settings: SettingsService,
        handle: &tokio::runtime::Handle,
        startup: BTreeMap<String, PaneState>,
    ) -> Self {
        Self::spawn_with(
            settings_write(settings),
            handle,
            startup,
            PANE_WRITE_DEBOUNCE,
        )
    }

    /// Starts the writer task with an injected `write` and `debounce`. The task ends when every
    /// [`PaneWriter`] is dropped, after writing what is still pending without waiting.
    pub(super) fn spawn_with(
        write: WriteBatch,
        handle: &tokio::runtime::Handle,
        startup: BTreeMap<String, PaneState>,
        debounce: Duration,
    ) -> Self {
        let panes = Arc::new(Mutex::new(Panes {
            current: startup,
            pending: BTreeMap::new(),
        }));
        let (wake, woken) = watch::channel(());
        let (flushes, flush_queue) = mpsc::unbounded_channel();
        handle.spawn(run_writer(
            Arc::clone(&panes),
            woken,
            flush_queue,
            write,
            debounce,
        ));
        Self {
            panes,
            wake,
            flushes,
        }
    }

    /// The pane's newest value this session, or `None` when it was never saved (use the
    /// split's default).
    pub fn get(&self, pane_id: &str) -> Option<PaneState> {
        lock(&self.panes).current.get(pane_id).copied()
    }

    /// Queues `state` for `pane_id`, replacing any value for that pane not yet written, and
    /// restarts the debounce wait. An id outside `[a-z0-9_.-]{1,64}` applies for the session but
    /// is never written.
    pub fn save(&self, pane_id: impl Into<String>, state: PaneState) {
        let pane_id = pane_id.into();
        let valid = is_valid_pane_id(&pane_id);
        {
            let mut panes = lock(&self.panes);
            panes.current.insert(pane_id.clone(), state);
            if valid {
                panes.pending.insert(pane_id, state);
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

    /// Writes every pending save now, skipping the debounce wait, and resolves once that write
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
}

/// The writer task: per burst of saves, wait for a quiet `debounce`, then write the batch. A
/// flush request cuts the wait short and is answered after the write. Writes never overlap, so
/// an older batch cannot land after a newer one.
async fn run_writer(
    panes: Arc<Mutex<Panes>>,
    mut woken: watch::Receiver<()>,
    mut flushes: mpsc::UnboundedReceiver<oneshot::Sender<()>>,
    write: WriteBatch,
    debounce: Duration,
) {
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
        write_pending(&panes, &write).await;
        for ack in acks {
            let _ = ack.send(());
        }
    }
    // Every writer is gone: flush a save that raced the close.
    write_pending(&panes, &write).await;
}

async fn write_pending(panes: &Mutex<Panes>, write: &WriteBatch) {
    let batch = std::mem::take(&mut lock(panes).pending);
    if batch.is_empty() {
        return;
    }
    let count = batch.len();
    match write(batch).await {
        Ok(()) => tracing::debug!(count, "pane sizes saved"),
        Err(error) => {
            tracing::warn!(%error, count, "pane sizes could not be saved; they apply until exit");
        }
    }
}

/// The map is plain data: a panic elsewhere cannot leave it inconsistent.
fn lock(panes: &Mutex<Panes>) -> MutexGuard<'_, Panes> {
    panes.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Writes each batch through `settings` (merged by [`merge_batch`]).
fn settings_write(settings: SettingsService) -> WriteBatch {
    Arc::new(move |batch| {
        let settings = settings.clone();
        Box::pin(async move { write_settings(&settings, batch).await })
    })
}

async fn write_settings(
    settings: &SettingsService,
    batch: BTreeMap<String, PaneState>,
) -> Result<(), String> {
    runtime::assert_off_ui_thread();
    settings
        .update(move |data| {
            merge_batch(&mut data.ui.panes, batch);
        })
        .await
        .map(drop)
        .map_err(|error| error.to_string())
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)] // waits on the async writer, never on a UI thread
mod tests;
