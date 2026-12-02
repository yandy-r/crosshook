//! Plain data of the Prefix Storage Health section: the bridge maps the
//! service's scan, cleanup and history types into these (paths come with a
//! home-redacted `display` form for the UI; the raw path is only sent back
//! to the service).

/// What a cleanup target is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CleanupKind {
    /// A prefix no profile references.
    OrphanPrefix,
    /// A staged trainer copy older than the stale threshold.
    StaleStagedTrainer,
}

impl CleanupKind {
    /// Short label for lists.
    pub fn label(self) -> &'static str {
        match self {
            Self::OrphanPrefix => "Orphan prefix",
            Self::StaleStagedTrainer => "Stale staged trainer",
        }
    }
}

/// One deletable item the scan reported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanupTarget {
    /// What it is.
    pub kind: CleanupKind,
    /// The prefix it belongs to, as the scan resolved it.
    pub prefix_path: String,
    /// The path that would be deleted, as the scan reported it.
    pub target_path: String,
    /// `target_path` with the home directory shown as `~`.
    pub display: String,
    /// Its size on disk.
    pub bytes: u64,
}

/// One scanned prefix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrefixRow {
    /// The resolved prefix path.
    pub path: String,
    /// `path` with the home directory shown as `~`.
    pub display: String,
    /// Total size on disk.
    pub total_bytes: u64,
    /// Size of its staged trainers.
    pub staged_bytes: u64,
    /// No profile references it.
    pub is_orphan: bool,
    /// Profiles that reference it.
    pub profiles: Vec<String>,
    /// Number of stale staged trainers in it.
    pub stale_count: usize,
}

/// A finished scan.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StorageScan {
    /// When it ran (RFC 3339).
    pub scanned_at: String,
    /// Every prefix found.
    pub prefixes: Vec<PrefixRow>,
    /// Every cleanup target found (orphans and stale staged trainers).
    pub targets: Vec<CleanupTarget>,
    /// Some profiles could not be read, so orphan detection may be
    /// incomplete.
    pub inventory_incomplete: bool,
}

impl StorageScan {
    /// Number of orphan-prefix targets.
    pub fn orphan_count(&self) -> usize {
        self.count(CleanupKind::OrphanPrefix)
    }

    /// Number of stale staged trainer targets.
    pub fn stale_count(&self) -> usize {
        self.count(CleanupKind::StaleStagedTrainer)
    }

    fn count(&self, kind: CleanupKind) -> usize {
        self.targets.iter().filter(|t| t.kind == kind).count()
    }
}

/// Order of the prefix table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SizeOrder {
    /// Largest prefix first.
    #[default]
    LargestFirst,
    /// Smallest prefix first.
    SmallestFirst,
}

impl SizeOrder {
    /// The other order.
    pub fn flipped(self) -> Self {
        match self {
            Self::LargestFirst => Self::SmallestFirst,
            Self::SmallestFirst => Self::LargestFirst,
        }
    }

    /// Label of the sort control.
    pub fn label(self) -> &'static str {
        match self {
            Self::LargestFirst => "Size: largest first",
            Self::SmallestFirst => "Size: smallest first",
        }
    }
}

/// The confirmation shown before anything is deleted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanupConfirm {
    /// Every target that would be deleted, largest first.
    pub targets: Vec<CleanupTarget>,
    /// Their total size.
    pub total_bytes: u64,
    /// `false` when the metadata database is unavailable: the cleanup is
    /// not recorded in the history.
    pub records_history: bool,
    /// Distinguishes successive confirmations (the page opens each once).
    pub seq: u64,
}

/// A target the service did not delete.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanupSkip {
    /// The target, home shown as `~`.
    pub display: String,
    /// Why, in user words ("changed since scan" for an allow-list miss).
    pub reason: String,
}

/// What a cleanup did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CleanupOutcome {
    /// Number of targets deleted.
    pub deleted: usize,
    /// Bytes freed.
    pub reclaimed_bytes: u64,
    /// Targets skipped or failed.
    pub skipped: Vec<CleanupSkip>,
}

/// Kind of a history row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryKind {
    /// One target.
    Target(CleanupKind),
    /// The per-cleanup total.
    Summary,
}

/// One cleanup audit row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryRow {
    /// When (RFC 3339).
    pub created_at: String,
    /// What the row records.
    pub kind: HistoryKind,
    /// The target path, home shown as `~` (empty for a summary).
    pub display: String,
    /// `deleted` or `skipped`.
    pub result: String,
    /// Why it was skipped, if it was.
    pub reason: Option<String>,
    /// Bytes freed (summary rows).
    pub bytes: u64,
}

/// The cleanup history.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum History {
    /// Not asked yet.
    #[default]
    NotLoaded,
    /// Being read.
    Loading,
    /// The metadata database is unavailable.
    Unavailable,
    /// The rows, newest first.
    Rows(Vec<HistoryRow>),
    /// Reading it failed.
    Failed(String),
}
