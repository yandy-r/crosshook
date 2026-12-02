//! The migration review (Classic `MigrationReviewModal.tsx` and `components/migration-review/`):
//! profiles whose Proton path no longer exists, each with a suggested replacement, applied one
//! at a time or as a batch of the selected rows. Writes go through the app's migration service,
//! which commits through `ProfileWriter`.
//!
//! The review is its own small state machine inside the page's view-model, reached through
//! [`ProtonManagerIntent::Migration`](super::ProtonManagerIntent::Migration) and answered with
//! [`ProtonManagerEffect::Migration`](super::ProtonManagerEffect::Migration). Everything here is
//! runtime-only.

use std::collections::{BTreeMap, BTreeSet};

use crate::ServiceError;

/// Which profile field holds the stale path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ProtonField {
    /// `steam.proton_path`.
    SteamProton,
    /// `runtime.proton_path`.
    RuntimeProton,
}

impl ProtonField {
    /// Classic's `FIELD_LABELS`.
    pub fn label(self) -> &'static str {
        match self {
            Self::SteamProton => "Steam Proton",
            Self::RuntimeProton => "Runtime Proton",
        }
    }
}

/// A row's identity: profile and field.
pub type RowKey = (String, ProtonField);

/// One suggested replacement.
#[derive(Debug, Clone, PartialEq)]
pub struct Suggestion {
    /// The profile.
    pub profile_name: String,
    /// The field.
    pub field: ProtonField,
    /// The stale tool's name.
    pub old_name: String,
    /// The replacement's name.
    pub new_name: String,
    /// The stale path, for display.
    pub old_path: String,
    /// The replacement path as the scan returned it; sent back unchanged.
    pub new_path: String,
    /// Match confidence, 0 to 1.
    pub confidence: f64,
    /// The replacement is a different major version.
    pub crosses_major_version: bool,
}

/// The confidence badge Classic shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confidence {
    /// A newer build of the same family.
    Upgrade,
    /// An older build of the same family.
    Older,
    /// A different major version.
    MajorChange,
    /// A different Proton family.
    DifferentFamily,
}

impl Confidence {
    /// The badge text.
    pub fn label(self) -> &'static str {
        match self {
            Self::Upgrade => "Upgrade",
            Self::Older => "Older version",
            Self::MajorChange => "Major version change",
            Self::DifferentFamily => "Different family",
        }
    }
}

impl Suggestion {
    /// The row's key.
    pub fn key(&self) -> RowKey {
        (self.profile_name.clone(), self.field)
    }

    /// Safe rows are pre-selected; the rest need manual review (Classic `isSafe`).
    pub fn is_safe(&self) -> bool {
        !self.crosses_major_version && self.confidence >= 0.75
    }

    /// Classic `getConfidenceInfo`.
    pub fn confidence(&self) -> Confidence {
        if self.confidence < 0.75 {
            Confidence::DifferentFamily
        } else if self.crosses_major_version {
            Confidence::MajorChange
        } else if self.confidence >= 0.9 {
            Confidence::Upgrade
        } else {
            Confidence::Older
        }
    }
}

/// A profile with a stale path and nothing to replace it with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unmatched {
    /// The profile.
    pub profile_name: String,
    /// The field.
    pub field: ProtonField,
    /// The stale path, for display.
    pub stale_path: String,
}

/// A scan.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MigrationScan {
    /// Rows with a replacement.
    pub suggestions: Vec<Suggestion>,
    /// Rows without one.
    pub unmatched: Vec<Unmatched>,
}

/// One migration to write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationRequest {
    /// The profile.
    pub profile_name: String,
    /// The field.
    pub field: ProtonField,
    /// The replacement path from the scan.
    pub new_path: String,
}

/// How applying one row ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowOutcome {
    /// Written.
    Applied,
    /// Nothing to do (the path was already valid).
    Skipped,
    /// Not written; a path-free reason.
    Failed(String),
}

/// A batch's outcome, as counted by the service.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BatchSummary {
    /// Rows written.
    pub applied: usize,
    /// Rows skipped.
    pub skipped: usize,
    /// Failed rows: profile and reason.
    pub failed: Vec<(String, String)>,
}

/// Where the review stands.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum ReviewPhase {
    /// Closed.
    #[default]
    Closed,
    /// The scan runs.
    Scanning,
    /// The rows are shown.
    Review(MigrationScan),
    /// The scan failed; the service's text.
    Failed(String),
}

/// The review's input.
#[derive(Debug, Clone, PartialEq)]
pub enum MigrationIntent {
    /// Open the review and scan.
    Open,
    /// Scan again.
    Rescan,
    /// The scan answered.
    Scanned {
        /// The `Scan` effect's token.
        token: u64,
        /// The rows, or why the scan failed.
        result: Result<MigrationScan, ServiceError>,
    },
    /// Select or clear a row.
    Toggle(RowKey),
    /// Select every safe row, or clear them all when they are all selected.
    ToggleAllSafe,
    /// Apply one row now.
    ApplyRow(RowKey),
    /// A single row's answer.
    RowApplied {
        /// The `ApplyOne` effect's token.
        token: u64,
        /// The row.
        key: RowKey,
        /// Its outcome.
        result: Result<RowOutcome, ServiceError>,
    },
    /// Apply every selected row as one batch.
    ApplySelected,
    /// The batch answered.
    BatchApplied {
        /// The `ApplyBatch` effect's token.
        token: u64,
        /// The summary, or why nothing was written.
        result: Result<BatchSummary, ServiceError>,
    },
    /// The review closed (Close, Escape or B).
    Close,
}

/// The review's service calls. Each carries a token its answer echoes; an answer whose token
/// is no longer awaited (the review closed, or a newer call replaced it) is ignored, since the
/// calls themselves are not cancelled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MigrationEffect {
    /// Scan every profile (read-only).
    Scan {
        /// Echoed by `Scanned`.
        token: u64,
    },
    /// Write one row.
    ApplyOne {
        /// Echoed by `RowApplied`.
        token: u64,
        /// The row.
        request: MigrationRequest,
    },
    /// Write these rows as one batch.
    ApplyBatch {
        /// Echoed by `BatchApplied`.
        token: u64,
        /// The rows.
        requests: Vec<MigrationRequest>,
    },
}

/// A result line shown above the rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewNotice {
    /// One row was written (or skipped).
    RowDone {
        /// The profile.
        profile_name: String,
        /// Applied or skipped.
        outcome: RowOutcome,
    },
    /// A batch finished.
    Batch(BatchSummary),
    /// A write was refused; the service's text.
    Failed(String),
}

/// The review's state.
#[derive(Debug, Clone, Default)]
pub struct MigrationReview {
    phase: ReviewPhase,
    selected: BTreeSet<RowKey>,
    /// Rows being written one at a time, with their call's token.
    applying_rows: BTreeMap<RowKey, u64>,
    /// The token of the batch being written.
    batch_token: Option<u64>,
    /// The token of the scan in flight.
    scan_token: Option<u64>,
    /// Safe rows were pre-selected by the first scan; later scans keep the user's choice,
    /// including an empty one.
    initialized: bool,
    /// The last token issued; survives Close, so answers from an earlier session never match.
    last_token: u64,
    notice: Option<ReviewNotice>,
}

impl MigrationReview {
    /// Whether the review is open.
    pub fn is_open(&self) -> bool {
        self.phase != ReviewPhase::Closed
    }

    /// The phase.
    pub fn phase(&self) -> &ReviewPhase {
        &self.phase
    }

    /// Whether `key` is selected.
    pub fn is_selected(&self, key: &RowKey) -> bool {
        self.selected.contains(key)
    }

    /// How many rows are selected.
    pub fn selected_count(&self) -> usize {
        self.selected.len()
    }

    /// Whether every safe row is selected (and there is one).
    pub fn all_safe_selected(&self) -> bool {
        let safe = self.safe_keys();
        !safe.is_empty() && safe.iter().all(|key| self.selected.contains(key))
    }

    /// Whether `key` (or the batch) is being written.
    pub fn is_applying(&self, key: &RowKey) -> bool {
        self.batch_token.is_some() || self.applying_rows.contains_key(key)
    }

    /// Whether a batch is being written.
    pub fn batch_running(&self) -> bool {
        self.batch_token.is_some()
    }

    /// The last result.
    pub fn notice(&self) -> Option<&ReviewNotice> {
        self.notice.as_ref()
    }

    fn rows(&self) -> &[Suggestion] {
        match &self.phase {
            ReviewPhase::Review(scan) => &scan.suggestions,
            _ => &[],
        }
    }

    fn safe_keys(&self) -> Vec<RowKey> {
        self.rows()
            .iter()
            .filter(|row| row.is_safe())
            .map(Suggestion::key)
            .collect()
    }

    fn request(&self, key: &RowKey) -> Option<MigrationRequest> {
        self.rows()
            .iter()
            .find(|row| &row.key() == key)
            .map(|row| MigrationRequest {
                profile_name: row.profile_name.clone(),
                field: row.field,
                new_path: row.new_path.clone(),
            })
    }

    /// Applies one review intent.
    pub fn reduce(&mut self, intent: MigrationIntent) -> Vec<MigrationEffect> {
        match intent {
            MigrationIntent::Open => {
                if self.is_open() {
                    return Vec::new();
                }
                self.reset();
                self.scan()
            }
            MigrationIntent::Rescan => {
                if !self.is_open() || self.busy() {
                    return Vec::new();
                }
                self.scan()
            }
            MigrationIntent::Scanned { token, result } => {
                if self.scan_token != Some(token) {
                    return Vec::new();
                }
                self.scan_token = None;
                match result {
                    Ok(scan) => {
                        // Safe rows start selected (Classic); a rescan keeps the user's choice
                        // for rows that are still listed.
                        let listed: BTreeSet<RowKey> =
                            scan.suggestions.iter().map(Suggestion::key).collect();
                        self.selected.retain(|key| listed.contains(key));
                        if !self.initialized {
                            self.initialized = true;
                            self.selected = scan
                                .suggestions
                                .iter()
                                .filter(|row| row.is_safe())
                                .map(Suggestion::key)
                                .collect();
                        }
                        self.phase = ReviewPhase::Review(scan);
                    }
                    Err(error) => self.phase = ReviewPhase::Failed(error.message),
                }
                Vec::new()
            }
            MigrationIntent::Toggle(key) => {
                if self.rows().iter().any(|row| row.key() == key)
                    && self.batch_token.is_none()
                    && !self.selected.remove(&key)
                {
                    self.selected.insert(key);
                }
                Vec::new()
            }
            MigrationIntent::ToggleAllSafe => {
                if self.batch_token.is_some() {
                    return Vec::new();
                }
                let safe = self.safe_keys();
                if self.all_safe_selected() {
                    for key in &safe {
                        self.selected.remove(key);
                    }
                } else {
                    self.selected.extend(safe);
                }
                Vec::new()
            }
            MigrationIntent::ApplyRow(key) => {
                if self.is_applying(&key) {
                    return Vec::new();
                }
                let Some(request) = self.request(&key) else {
                    return Vec::new();
                };
                let token = self.issue();
                self.applying_rows.insert(key, token);
                vec![MigrationEffect::ApplyOne { token, request }]
            }
            MigrationIntent::RowApplied { token, key, result } => {
                if self.applying_rows.get(&key) != Some(&token) {
                    return Vec::new();
                }
                self.applying_rows.remove(&key);
                self.selected.remove(&key);
                self.notice = Some(match result {
                    Ok(outcome) => ReviewNotice::RowDone {
                        profile_name: key.0,
                        outcome,
                    },
                    Err(error) => ReviewNotice::Failed(error.message),
                });
                self.refresh()
            }
            MigrationIntent::ApplySelected => {
                if self.busy() {
                    return Vec::new();
                }
                let requests: Vec<MigrationRequest> = self
                    .rows()
                    .iter()
                    .filter(|row| self.selected.contains(&row.key()))
                    .filter_map(|row| self.request(&row.key()))
                    .collect();
                if requests.is_empty() {
                    return Vec::new();
                }
                let token = self.issue();
                self.batch_token = Some(token);
                vec![MigrationEffect::ApplyBatch { token, requests }]
            }
            MigrationIntent::BatchApplied { token, result } => {
                if self.batch_token != Some(token) {
                    return Vec::new();
                }
                self.batch_token = None;
                self.notice = Some(match result {
                    Ok(summary) => {
                        self.selected.clear();
                        ReviewNotice::Batch(summary)
                    }
                    Err(error) => ReviewNotice::Failed(error.message),
                });
                self.refresh()
            }
            MigrationIntent::Close => {
                // A write in flight still finishes in the service; its answer is ignored.
                self.reset();
                self.phase = ReviewPhase::Closed;
                Vec::new()
            }
        }
    }

    fn busy(&self) -> bool {
        self.batch_token.is_some() || !self.applying_rows.is_empty()
    }

    /// A fresh session that keeps the token counter.
    fn reset(&mut self) {
        let last_token = self.last_token;
        *self = Self {
            last_token,
            ..Self::default()
        };
    }

    fn issue(&mut self) -> u64 {
        self.last_token += 1;
        self.last_token
    }

    fn scan(&mut self) -> Vec<MigrationEffect> {
        let token = self.issue();
        self.phase = ReviewPhase::Scanning;
        self.scan_token = Some(token);
        vec![MigrationEffect::Scan { token }]
    }

    /// Rescans after a write so the list shows what is still stale.
    fn refresh(&mut self) -> Vec<MigrationEffect> {
        if !self.is_open() || self.busy() {
            return Vec::new();
        }
        self.scan()
    }
}
