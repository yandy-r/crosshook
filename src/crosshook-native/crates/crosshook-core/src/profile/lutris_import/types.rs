use crate::profile::GameProfile;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LutrisImportPreview {
    pub entries: Vec<LutrisImportEntry>,
    pub lutris_root: Option<PathBuf>,
    pub diagnostics: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LutrisImportEntry {
    pub source_path: PathBuf,
    pub suggested_name: String,
    pub game_name: String,
    pub runner: String,
    pub mapped: GameProfile,
    pub warnings: Vec<String>,
    pub importable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LutrisImportOutcome {
    Imported,
    Skipped,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LutrisImportEntryResult {
    pub entry: LutrisImportEntry,
    pub outcome: LutrisImportOutcome,
    pub profile_name: Option<String>,
    pub profile_path: Option<PathBuf>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LutrisImportResult {
    pub results: Vec<LutrisImportEntryResult>,
    pub imported_count: usize,
    pub skipped_count: usize,
    pub failed_count: usize,
}

/// Per-entry progress report of a Lutris import batch: enough identity for a
/// caller to update the matching row, plus the terminal status the entry
/// reached. One is reported per entry, in submission order, as soon as the
/// entry is settled.
///
/// Runtime-only: it is never persisted and does not cross the Classic IPC
/// boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LutrisImportProgress {
    /// Zero-based position of the entry in the submitted batch.
    pub index: usize,
    /// Number of entries in the batch.
    pub total: usize,
    /// Lutris config file the entry was built from; identifies the preview row.
    pub source_path: PathBuf,
    /// Profile name as recorded in the entry result (trimmed when it validated).
    pub suggested_name: String,
    /// Terminal status the entry reached.
    pub outcome: LutrisImportOutcome,
    /// Profile name written, for an imported entry.
    pub profile_name: Option<String>,
    /// Skip reason or failure text, when any.
    pub error: Option<String>,
}

impl LutrisImportProgress {
    /// The report for the entry at `index` of a `total`-entry batch.
    pub(crate) fn of(index: usize, total: usize, result: &LutrisImportEntryResult) -> Self {
        Self {
            index,
            total,
            source_path: result.entry.source_path.clone(),
            suggested_name: result.entry.suggested_name.clone(),
            outcome: result.outcome,
            profile_name: result.profile_name.clone(),
            error: result.error.clone(),
        }
    }
}
