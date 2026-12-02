//! Bounded in-process event fan-out.

use crosshook_core::launch::{SessionId, SessionKind};
use tokio::sync::broadcast::{self, error::RecvError};

use crate::error::AppError;

/// Capacity used by [`EventBus::default`].
pub const DEFAULT_EVENT_CAPACITY: usize = 256;

/// Largest capacity [`EventBus::new`] accepts.
pub const MAX_EVENT_CAPACITY: usize = 1 << 20;

/// A startup task whose result is retained in the startup report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StartupJobKind {
    /// Enriched profile health batch.
    HealthBatch,
    /// Offline readiness scan notification.
    OfflineReadiness,
    /// Steam and trainer version correlation scan.
    VersionScan,
    /// Refresh of the umu compatibility database.
    UmuRefresh,
    /// Initial Flatpak background portal request.
    BackgroundPortal,
}

/// Runtime-only correlation token for one caller-originated profile write.
///
/// The native autosave bridge derives this from its save request id and maps
/// it back to that id when it receives the event. It is never persisted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize)]
pub struct WriteOrigin {
    mount: u64,
    seq: u64,
}

impl WriteOrigin {
    /// Creates a token from the caller's instance and sequence components.
    #[must_use]
    pub const fn new(mount: u64, seq: u64) -> Self {
        Self { mount, seq }
    }

    /// Caller instance component.
    #[must_use]
    pub const fn mount(self) -> u64 {
        self.mount
    }

    /// Per-instance sequence component.
    #[must_use]
    pub const fn seq(self) -> u64 {
        self.seq
    }
}

/// Why profiles changed. Serialized internally tagged as
/// `{"kind":"<snake_case>", ...fields}` inside the `profiles-changed` payload.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProfileChangeReason {
    /// Profile content was written (full save, section save, ProtonDB accept).
    Saved,
    /// A profile was removed; `names` holds the removed name.
    Deleted,
    /// A profile was renamed; `names` holds the new name.
    Renamed {
        /// Name before the rename.
        from: String,
    },
    /// A profile was copied; `names` holds the copy's name.
    Duplicated,
    /// A favorite flag changed (metadata only; never affects health).
    FavoriteToggled,
    /// A config revision was restored.
    RolledBack,
    /// A bundled or manual optimization preset was applied.
    PresetApplied,
    /// Profiles were imported (legacy or Lutris).
    Imported,
    /// Proton path migrations were applied.
    Migrated,
}

/// Event delivered to subscribers.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum AppEvent {
    /// Subscriber fell behind and `missed` events were dropped; re-read state.
    Resync {
        /// Number of events the subscriber missed.
        missed: u64,
    },
    /// A job result is available in the live startup snapshot.
    StartupJobFinished {
        /// Completed startup task.
        job: StartupJobKind,
    },
    /// The Flatpak Background portal retry started or resolved.
    BackgroundProtectionChanged,
    /// Profiles changed on disk or in metadata. `names` lists the affected
    /// profiles; an empty list is reserved for conservative resyncs.
    ProfilesChanged {
        /// Why the profiles changed.
        reason: ProfileChangeReason,
        /// Affected profile names.
        names: Vec<String>,
        /// Runtime-only caller token when this write supplied one.
        origin: Option<WriteOrigin>,
    },
    /// An explicit art fetch refreshed game art on disk. Views invalidate
    /// runtime image/backdrop caches; no profile persistence is implied.
    GameArtChanged,
    /// The startup health batch finished successfully; the full result is in
    /// the startup snapshot. Counts only. Published right after the matching
    /// [`AppEvent::StartupJobFinished`].
    HealthScanCompleted {
        /// Profiles validated.
        total: usize,
        /// Profiles whose status is healthy.
        healthy: usize,
        /// Profiles whose status is stale.
        stale: usize,
        /// Profiles whose status is broken.
        broken: usize,
    },
    /// The startup offline-readiness notice finished successfully. Published
    /// right after the matching [`AppEvent::StartupJobFinished`].
    OfflineReadinessScanCompleted {
        /// Number of profiles the readiness scan covered.
        total_profiles: usize,
    },
    /// The startup version-correlation scan finished successfully. Published
    /// right after the matching [`AppEvent::StartupJobFinished`].
    VersionScanCompleted {
        /// Profiles whose manifest and trainer hash were compared.
        scanned: u32,
        /// Profiles whose game or trainer version changed since the snapshot.
        mismatches: u32,
    },
    /// A launch session entered the session registry. `seq` is the registry
    /// change sequence (strictly increasing in bus order), comparable with
    /// the `seq` of [`LaunchService::running_sessions_snapshot`](crate::services::launch::LaunchService::running_sessions_snapshot).
    SessionStarted {
        /// Registry id of the session.
        session_id: SessionId,
        /// Trimmed profile name; `None` for unsaved (anonymous) launches.
        profile_name: Option<String>,
        /// Game or trainer.
        kind: SessionKind,
        /// Registry change sequence.
        seq: u64,
    },
    /// A launch session left the session registry. Published exactly once
    /// per session. `code` / `signal` are the child's exit status when known;
    /// both are `None` after a spawn failure, a dropped finalizer, a
    /// `start_game` future cancelled before the session task existed, or a
    /// Steam game exit observed by the process watch.
    SessionExited {
        /// Registry id of the session.
        session_id: SessionId,
        /// Trimmed profile name; `None` for unsaved (anonymous) launches.
        profile_name: Option<String>,
        /// Game or trainer.
        kind: SessionKind,
        /// Exit code, when the child exited normally.
        code: Option<i32>,
        /// Terminating signal, when the child was killed by one.
        signal: Option<i32>,
        /// Registry change sequence.
        seq: u64,
    },
}

/// Bounded broadcast bus. Slow subscribers lose the oldest events and are told
/// via [`AppEvent::Resync`]; publishers never block.
#[derive(Debug, Clone)]
pub struct EventBus {
    tx: broadcast::Sender<AppEvent>,
}

impl EventBus {
    /// Creates a bus retaining at most `capacity` events per lagging subscriber.
    ///
    /// # Errors
    /// Validation error when `capacity` is zero or above [`MAX_EVENT_CAPACITY`].
    pub fn new(capacity: usize) -> Result<Self, AppError> {
        if capacity == 0 || capacity > MAX_EVENT_CAPACITY {
            return Err(AppError::validation(
                "event_capacity",
                "event capacity must be between 1 and MAX_EVENT_CAPACITY",
            ));
        }
        Ok(Self {
            tx: broadcast::channel(capacity).0,
        })
    }

    /// Publishes `event`; returns how many subscribers it was queued for.
    /// Returns `0` (not an error) when nobody is subscribed.
    pub fn publish(&self, event: AppEvent) -> usize {
        // `send` only fails when there are no receivers; that is a normal state.
        self.tx.send(event).unwrap_or(0)
    }

    /// Subscribes from the next published event onward.
    pub fn subscribe(&self) -> EventReceiver {
        EventReceiver {
            rx: self.tx.subscribe(),
        }
    }
}

impl Default for EventBus {
    fn default() -> Self {
        Self {
            tx: broadcast::channel(DEFAULT_EVENT_CAPACITY).0,
        }
    }
}

/// Subscription to an [`EventBus`].
#[derive(Debug)]
pub struct EventReceiver {
    rx: broadcast::Receiver<AppEvent>,
}

impl EventReceiver {
    /// Awaits the next event. A lag is reported as [`AppEvent::Resync`] and the
    /// retained tail follows. `None` once the bus is dropped and drained.
    pub async fn recv(&mut self) -> Option<AppEvent> {
        match self.rx.recv().await {
            Ok(event) => Some(event),
            Err(RecvError::Lagged(missed)) => Some(AppEvent::Resync { missed }),
            Err(RecvError::Closed) => None,
        }
    }
}

#[cfg(test)]
mod tests;
