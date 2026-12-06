//! Dependency panel data shared with the UI bridge.

use crate::launch::{DependencyStatus, GateScope, InstallCompletion, RepairStatus};

/// A snapshot of the service's dependency, tool and repair status.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Snapshot {
    /// The journal snapshot, absent when it could not be read.
    pub repair: Option<RepairStatus>,
    /// The latest automatic recovery.
    pub recovery: Option<Recovery>,
    /// Cached results for the profile and prefix.
    pub packages: Vec<ObservedDependency>,
    /// Whether the cache was readable.
    pub packages_known: bool,
    /// The tool a check or install runs with (the service's own selection
    /// for this profile and prefix, not raw detection).
    pub tool: Option<String>,
    /// Whether the tool selection was read.
    pub tool_known: bool,
    /// Fixed text: why the tool that runs is not the one Settings named, or
    /// why no tool can run for this prefix. `None` when no tool was found
    /// at all (the panel then offers the install help).
    pub tool_notice: Option<String>,
    /// Offline mode blocks downloads.
    pub offline: bool,
    /// The initial status read has completed.
    pub loaded: bool,
}

impl Snapshot {
    /// The panel's tool line: the tool that runs, when one can.
    pub fn tool_caption(&self) -> Option<String> {
        self.tool
            .as_deref()
            .map(|tool| format!("Dependency tool · {tool}"))
    }
}

/// A dependency observation and its freshness as reported by the service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObservedDependency {
    /// Package and observed state.
    pub status: DependencyStatus,
    /// Observation time as Unix nanoseconds, when available.
    pub checked_at: Option<i64>,
}

/// Automatic journal recovery for this prefix during the current session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recovery {
    /// The Windows version was verified and the entry was deleted.
    Restored,
    /// The journal remains after a failed attempt.
    Failed(Option<String>),
}

/// User action performed through the dependency service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Check installed packages.
    Check,
    /// Install the confirmed packages.
    Install(Vec<String>),
    /// Restore the Windows version recorded in the journal.
    Repair,
}

/// Successful service response for a completed panel action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionOutcome {
    /// Live check results.
    Checked(Vec<ObservedDependency>),
    /// Install and restore can have different outcomes.
    Installed(InstallCompletion),
    /// The repair job finished.
    RepairFinished {
        /// Whether the service verified that the restore record was cleared.
        cleared: bool,
    },
}

/// Panel inputs from the profile, UI or a service response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Intent {
    /// The selected profile's saved scope.
    Scope(GateScope),
    /// Refresh when the prefix's lock changes or an operation ends.
    Refresh,
    /// A snapshot for one scope and read.
    Loaded {
        /// Scope generation.
        generation: u64,
        /// Snapshot sequence.
        read_id: u64,
        /// Service snapshot.
        snapshot: Snapshot,
    },
    /// Start a user action in the scope where it was confirmed.
    Run {
        /// Scope generation.
        generation: u64,
        /// User action.
        action: Action,
    },
    /// Apply the result of the active action.
    Finished {
        /// Scope generation.
        generation: u64,
        /// Result (errors are safe display text).
        outcome: Result<ActionOutcome, String>,
    },
}

/// Work requested from the bridge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Fetch repair and dependency status and detect the host tool.
    Load {
        /// Scope generation.
        generation: u64,
        /// Snapshot sequence.
        read_id: u64,
        /// Service target.
        scope: GateScope,
    },
    /// Run an action through the service.
    Run {
        /// Scope generation.
        generation: u64,
        /// User action.
        action: Action,
        /// Service target.
        scope: GateScope,
    },
}
