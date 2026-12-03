//! Tap subscriptions and the cancellable synchronization flow.

use crate::{ServiceError, ViewModel};

/// The settings identity of a tap.
#[derive(Clone, Debug, Default, Eq, Hash, PartialEq)]
pub struct Tap {
    /// Repository address.
    pub url: String,
    /// Explicit branch when the repository default is overridden.
    pub branch: Option<String>,
    /// Explicit commit when the subscription is pinned.
    pub pinned_commit: Option<String>,
}

/// Tap controls can load independently of the catalog.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Snapshot {
    /// Current subscriptions.
    pub taps: Vec<Tap>,
    /// Whether synchronization is disabled by Offline Mode.
    pub offline: bool,
    /// Whether the persisted catalog is available.
    pub catalog_available: bool,
}

/// A synchronization update from the job stream.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Progress {
    /// Completed units.
    pub current: u64,
    /// Total units if the job knows the length of the work.
    pub total: Option<u64>,
    /// Current stage.
    pub message: Option<String>,
}

/// The terminal state the Browse screen can show after a sync.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SyncResult {
    /// The sync completed. These taps used a cached checkout.
    Complete(Vec<Tap>),
    /// The job was cancelled.
    Cancelled,
}

/// The current tap operation.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum Operation {
    /// Tap controls are idle.
    #[default]
    Idle,
    /// Reading a settings snapshot.
    Loading,
    /// Updating subscriptions.
    Updating,
    /// Starting a job. A cancel requested here waits for the handle.
    StartingSync,
    /// A job is running, with the most recent progress if any.
    Syncing(Option<Progress>),
    /// Waiting for the job to acknowledge cancellation.
    Cancelling,
}

/// Inputs from the tap controls and the Community bridge.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Intent {
    /// Load settings for the current view.
    Load,
    /// Settings load result.
    Loaded(Result<Snapshot, ServiceError>),
    /// Subscribe to a repository.
    Add(Tap),
    /// Remove an existing subscription.
    Remove(Tap),
    /// Subscription mutation result.
    Updated(Result<Vec<Tap>, ServiceError>),
    /// Start a job.
    Sync,
    /// The bridge has acquired the job handle.
    SyncStarted,
    /// Progress from this job.
    SyncProgress(Progress),
    /// The start failed or the job ended.
    SyncFinished(Result<SyncResult, ServiceError>),
    /// Cancel the current job.
    Cancel,
}

/// Service work described by the reducer.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Effect {
    /// Read subscription settings.
    Load,
    /// Add a tap through the Community service.
    Add(Tap),
    /// Remove a tap through the Community service.
    Remove(Tap),
    /// Start the supervised sync job.
    Sync,
    /// Cancel the current job by its handle.
    Cancel,
    /// Refresh the browse list after a settings or sync change.
    RefreshCatalog,
}

/// State for the tap panel. Commands and in-flight state are runtime-only.
#[derive(Debug, Default)]
pub struct TapModel {
    /// Last loaded subscription settings.
    pub snapshot: Option<Snapshot>,
    /// Operation currently owning the controls.
    pub operation: Operation,
    /// Error from the most recent operation.
    pub error: Option<ServiceError>,
    /// Outcome of the last sync.
    pub last_sync: Option<SyncResult>,
}

impl ViewModel for TapModel {
    type Intent = Intent;
    type Effect = Effect;

    fn reduce(&mut self, intent: Intent) -> Vec<Effect> {
        match intent {
            Intent::Load if self.operation == Operation::Idle => {
                self.begin(Operation::Loading, Effect::Load)
            }
            Intent::Loaded(result) if self.operation == Operation::Loading => {
                self.operation = Operation::Idle;
                match result {
                    Ok(snapshot) => self.snapshot = Some(snapshot),
                    Err(error) => self.error = Some(error),
                }
                vec![Effect::RefreshCatalog]
            }
            Intent::Add(tap) if self.can_edit() => {
                self.begin(Operation::Updating, Effect::Add(tap))
            }
            Intent::Remove(tap) if self.can_edit() => {
                self.begin(Operation::Updating, Effect::Remove(tap))
            }
            Intent::Updated(result) if self.operation == Operation::Updating => {
                self.operation = Operation::Idle;
                match result {
                    Ok(taps) => {
                        if let Some(snapshot) = &mut self.snapshot {
                            snapshot.taps = taps;
                        }
                        vec![Effect::RefreshCatalog]
                    }
                    Err(error) => {
                        self.error = Some(error);
                        Vec::new()
                    }
                }
            }
            Intent::Sync if self.can_sync() => self.begin(Operation::StartingSync, Effect::Sync),
            Intent::SyncStarted if self.operation == Operation::StartingSync => {
                self.operation = Operation::Syncing(None);
                Vec::new()
            }
            Intent::SyncStarted if self.operation == Operation::Cancelling => vec![Effect::Cancel],
            Intent::SyncProgress(progress) if matches!(self.operation, Operation::Syncing(_)) => {
                self.operation = Operation::Syncing(Some(progress));
                Vec::new()
            }
            Intent::Cancel if self.operation == Operation::StartingSync => {
                self.operation = Operation::Cancelling;
                Vec::new()
            }
            Intent::Cancel if matches!(self.operation, Operation::Syncing(_)) => {
                self.begin(Operation::Cancelling, Effect::Cancel)
            }
            Intent::SyncFinished(result)
                if matches!(
                    self.operation,
                    Operation::StartingSync | Operation::Syncing(_) | Operation::Cancelling
                ) =>
            {
                self.operation = Operation::Idle;
                match result {
                    Ok(outcome) => self.last_sync = Some(outcome),
                    Err(error) => self.error = Some(error),
                }
                vec![Effect::RefreshCatalog]
            }
            _ => Vec::new(),
        }
    }
}

impl TapModel {
    /// Tap settings are editable even when the catalog is degraded or offline.
    pub fn can_edit(&self) -> bool {
        self.operation == Operation::Idle && self.snapshot.is_some()
    }

    /// A sync requires at least one subscription and online mode.
    pub fn can_sync(&self) -> bool {
        self.can_edit()
            && self
                .snapshot
                .as_ref()
                .is_some_and(|snapshot| !snapshot.offline && !snapshot.taps.is_empty())
    }

    fn begin(&mut self, operation: Operation, effect: Effect) -> Vec<Effect> {
        self.operation = operation;
        self.error = None;
        vec![effect]
    }
}

#[cfg(test)]
mod tests;
