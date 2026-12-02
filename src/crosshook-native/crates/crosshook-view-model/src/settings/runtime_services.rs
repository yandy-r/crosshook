//! Runtime-only state for the Advanced Settings controls.

use crate::{ServiceError, ServiceErrorKind, ViewModel};

/// Flatpak background protection as presented by the native UI.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum BackgroundProtection {
    /// The request is in flight.
    #[default]
    Pending,
    /// The portal granted protection.
    Granted,
    /// The portal denied the request.
    Denied,
    /// The portal could not be reached.
    Unavailable,
    /// The portal does not apply to a native installation.
    NotApplicable,
}

/// A count of every kind of stored GAMEID lookup.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CacheCounts {
    /// Cached matches, including stale entries.
    pub hits: i64,
    /// Cached lookups with no match.
    pub misses: i64,
    /// Cached request errors.
    pub errors: i64,
}

impl CacheCounts {
    /// Whether clearing would remove any rows.
    pub fn is_empty(self) -> bool {
        self == Self::default()
    }
}

/// The effective local umu CSV.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatabaseStatus {
    /// Timestamp formatted for display.
    pub updated_at: String,
    /// Whether CrossHook downloaded this copy.
    pub downloaded: bool,
    /// Number of distinct store and game pairs.
    pub entries: usize,
}

/// CSV coverage for one profile, shared with the launch preview.
pub use crate::launch::preview::CsvCoverage as Coverage;

/// Result of a selected-profile or all-profile check.
pub type CoverageRows = Vec<(String, Coverage)>;

/// Runtime services read by the bridge on mount and on app events.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Snapshot {
    /// Current protection status.
    pub background: BackgroundProtection,
    /// Whether the portal request can be retried.
    pub can_retry_background: bool,
    /// Whether the bootstrap refresh has yet to finish.
    pub startup_refreshing: bool,
    /// Last startup refresh check timestamp, if available.
    pub startup_checked_at: Option<String>,
    /// Failure detail for the bootstrap refresh.
    pub startup_refresh_error: Option<String>,
    /// Effective database, if readable.
    pub database: Option<DatabaseStatus>,
    /// Cache size, absent when SQLite is unavailable.
    pub cache: Option<CacheCounts>,
    /// Saved profiles available to check.
    pub profiles: Vec<String>,
    /// Failure to list saved profiles.
    pub profile_error: Option<String>,
}

/// Outcome of checking the upstream database.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefreshResult {
    /// Whether a new CSV was downloaded.
    pub refreshed: bool,
    /// Local timestamp when this check completed.
    pub checked_at: String,
}

/// Runtime operations for the bridge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Read the current services state. Older reads are ignored.
    Load(u64),
    /// Refresh the local CSV.
    Refresh,
    /// Clear the cache if these confirmed counts still match.
    Clear(CacheCounts),
    /// Check a single profile or all saved profiles.
    Check {
        /// Request identifier echoed in the response.
        request: u64,
        /// Profile name, or all profiles.
        selected: Option<String>,
    },
    /// Retry a failed Flatpak Background portal request.
    RetryBackground,
}

/// User actions and responses for Advanced Settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Intent {
    /// Load or re-read after a relevant app event.
    Reload,
    /// Source data changed. Discard results and re-read the services.
    CoverageChanged,
    /// Result of a snapshot read.
    Loaded(u64, Result<Snapshot, ServiceError>),
    /// Refresh now.
    Refresh,
    /// Refresh completion.
    Refreshed(Result<RefreshResult, ServiceError>),
    /// Clear after the user confirmed the displayed counts.
    ClearConfirmed(CacheCounts),
    /// Clear completion with the actual number removed.
    Cleared(Result<usize, ServiceError>),
    /// Select one profile or the all-profiles option.
    Select(Option<String>),
    /// Run a coverage check for the current selection.
    Check,
    /// Completed coverage check.
    Checked(u64, Result<CoverageRows, ServiceError>),
    /// Request another portal grant.
    RetryBackground,
    /// Portal retry completed.
    BackgroundRetried(Result<(), ServiceError>),
}

/// Runtime state and in-flight actions for Advanced Settings.
#[derive(Debug, Default)]
pub struct RuntimeServices {
    /// Most recent services snapshot.
    pub snapshot: Option<Snapshot>,
    /// Current snapshot read failure.
    pub load_error: Option<ServiceError>,
    /// User refresh in progress.
    pub refreshing: bool,
    /// User cache clear in progress.
    pub clearing: bool,
    /// Coverage check in progress.
    pub checking: bool,
    /// Portal retry in progress.
    pub retrying_background: bool,
    /// Last refresh result.
    pub refresh_result: Option<Result<RefreshResult, ServiceError>>,
    /// Last clear result.
    pub clear_result: Option<Result<usize, ServiceError>>,
    /// Last coverage result.
    pub coverage_result: Option<Result<CoverageRows, ServiceError>>,
    /// Last retry error, if the request could not be started.
    pub background_error: Option<ServiceError>,
    /// Selected profile. None means all profiles.
    pub selected: Option<String>,
    request: u64,
    coverage_request: u64,
}

impl RuntimeServices {
    /// Whether the Refresh button should be enabled.
    pub fn can_refresh(&self) -> bool {
        !self.refreshing
            && self
                .snapshot
                .as_ref()
                .is_some_and(|state| !state.startup_refreshing)
    }

    /// Counts available for a clear confirmation.
    pub fn clearable_counts(&self) -> Option<CacheCounts> {
        self.snapshot
            .as_ref()?
            .cache
            .filter(|counts| !self.clearing && !counts.is_empty())
    }

    /// Whether a profile coverage check can start.
    pub fn can_check(&self) -> bool {
        !self.checking
            && self
                .snapshot
                .as_ref()
                .is_some_and(|state| !state.profiles.is_empty())
    }

    /// Whether the Background portal can be requested again.
    pub fn can_retry_background(&self) -> bool {
        !self.retrying_background
            && self
                .snapshot
                .as_ref()
                .is_some_and(|state| state.can_retry_background)
    }

    fn invalidate_coverage(&mut self) {
        self.coverage_request += 1;
        self.checking = false;
        self.coverage_result = None;
    }

    fn reload(&mut self) -> Vec<Effect> {
        self.request += 1;
        vec![Effect::Load(self.request)]
    }
}

impl ViewModel for RuntimeServices {
    type Intent = Intent;
    type Effect = Effect;

    fn reduce(&mut self, intent: Intent) -> Vec<Effect> {
        match intent {
            Intent::Reload => return self.reload(),
            Intent::CoverageChanged => {
                self.invalidate_coverage();
                return self.reload();
            }
            Intent::Loaded(id, result) if id == self.request => match result {
                Ok(snapshot) => {
                    if self
                        .selected
                        .as_ref()
                        .is_some_and(|name| !snapshot.profiles.contains(name))
                    {
                        self.selected = None;
                        self.invalidate_coverage();
                    }
                    self.snapshot = Some(snapshot);
                    self.load_error = None;
                }
                Err(error) => self.load_error = Some(error),
            },
            Intent::Refresh if self.can_refresh() => {
                self.refreshing = true;
                self.refresh_result = None;
                return vec![Effect::Refresh];
            }
            Intent::Refreshed(result) => {
                self.refreshing = false;
                if result.as_ref().is_ok_and(|outcome| outcome.refreshed) {
                    self.invalidate_coverage();
                }
                self.refresh_result = Some(result);
                return self.reload();
            }
            Intent::ClearConfirmed(counts) if self.clearable_counts() == Some(counts) => {
                self.clearing = true;
                self.clear_result = None;
                return vec![Effect::Clear(counts)];
            }
            Intent::ClearConfirmed(_) if !self.clearing => {
                self.clear_result = Some(Err(ServiceError::new(
                    ServiceErrorKind::Conflict,
                    "The GAMEID cache changed. Review the new counts and try again.",
                )));
            }
            Intent::Cleared(result) => {
                if let (Ok(_), Some(snapshot)) = (&result, self.snapshot.as_mut()) {
                    snapshot.cache = Some(CacheCounts::default());
                }
                self.clearing = false;
                self.clear_result = Some(result);
                return self.reload();
            }
            Intent::Select(selected) if !self.checking => {
                self.selected = selected;
                self.coverage_result = None;
            }
            Intent::Check if self.can_check() => {
                self.checking = true;
                self.coverage_result = None;
                self.coverage_request += 1;
                return vec![Effect::Check {
                    request: self.coverage_request,
                    selected: self.selected.clone(),
                }];
            }
            Intent::Checked(request, result) if request == self.coverage_request => {
                self.checking = false;
                self.coverage_result = Some(result);
            }
            Intent::RetryBackground if self.can_retry_background() => {
                self.retrying_background = true;
                self.background_error = None;
                return vec![Effect::RetryBackground];
            }
            Intent::BackgroundRetried(result) => {
                self.retrying_background = false;
                self.background_error = result.err();
                if let Some(snapshot) = self.snapshot.as_mut() {
                    snapshot.can_retry_background = false;
                }
                return self.reload();
            }
            _ => {}
        }
        Vec::new()
    }
}

#[cfg(test)]
mod tests;
