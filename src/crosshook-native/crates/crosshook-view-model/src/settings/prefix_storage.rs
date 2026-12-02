//! Prefix Storage Health (Classic `PrefixStorageHealthSection`): scan the
//! CrossHook-managed prefixes, pick cleanup targets, confirm, clean up and
//! read the cleanup history.
//!
//! Nothing is deleted without an explicit confirm: [`StorageIntent::RequestCleanup`]
//! only opens a [`CleanupConfirm`] listing every selected path, and only
//! [`StorageIntent::AnswerCleanup`]`(true)` emits [`StorageEffect::Cleanup`].
//! The view-model only ever sends back targets the last scan listed; the
//! service re-validates each one against a fresh scan and skips the rest.
//!
//! State is runtime-only. Scan results are recomputed on demand; history
//! comes from the metadata database (existing tables).

mod types;

pub use types::{
    CleanupConfirm, CleanupKind, CleanupOutcome, CleanupSkip, CleanupTarget, History, HistoryKind,
    HistoryRow, PrefixRow, SizeOrder, StorageScan,
};

use std::collections::BTreeSet;

use crate::error::{ServiceError, ServiceErrorKind};
use crate::ViewModel;

/// Most targets one cleanup may delete, so the confirmation can list every
/// path in full (the dialog's detail text is bounded).
pub const MAX_CLEANUP_TARGETS: usize = 18;

/// User actions and service answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StorageIntent {
    /// The section was shown: loads the history once.
    Mount,
    /// Runs (or re-runs) a scan.
    Scan,
    /// Cancels the running scan.
    CancelScan,
    /// The scan ended.
    Scanned(Result<StorageScan, ServiceError>),
    /// Toggles one target (by `target_path`) in the selection.
    ToggleTarget(String),
    /// Selects every target of the last scan.
    SelectAll,
    /// Clears the selection.
    ClearSelection,
    /// Flips the prefix table's size order.
    ToggleSizeOrder,
    /// Opens the confirmation for the selected targets.
    RequestCleanup,
    /// The user's answer to the confirmation.
    AnswerCleanup(bool),
    /// The cleanup ended.
    CleanedUp(Result<CleanupOutcome, ServiceError>),
    /// The history arrived.
    HistoryLoaded(Result<History, ServiceError>),
}

/// Service calls, as data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StorageEffect {
    /// Reads the cleanup history.
    LoadHistory,
    /// Runs the scan job; answers with [`StorageIntent::Scanned`].
    Scan,
    /// Cancels the scan job; nothing answers (the scan resolves `Cancelled`).
    CancelScan,
    /// Cleans up these targets (re-validated by the service).
    Cleanup(Vec<CleanupTarget>),
}

/// Where the scan stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScanPhase {
    /// No scan is running.
    #[default]
    Idle,
    /// The scan job runs.
    Scanning,
    /// Cancel was asked; waiting for the job to stop.
    Cancelling,
}

/// The Prefix Storage Health section's state.
#[derive(Debug, Clone, Default)]
pub struct PrefixStorageModel {
    mounted: bool,
    phase: ScanPhase,
    scan: Option<StorageScan>,
    selected: BTreeSet<String>,
    order: SizeOrder,
    confirm: Option<CleanupConfirm>,
    confirm_seq: u64,
    cleaning: bool,
    outcome: Option<CleanupOutcome>,
    error: Option<String>,
    notice: Option<String>,
    history: History,
}

impl PrefixStorageModel {
    /// A model with no scan and the history not loaded yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// The scan phase.
    pub fn phase(&self) -> ScanPhase {
        self.phase
    }

    /// Whether a scan or a cleanup runs (actions are disabled meanwhile).
    pub fn is_busy(&self) -> bool {
        self.phase != ScanPhase::Idle || self.cleaning
    }

    /// Whether the cleanup runs.
    pub fn is_cleaning(&self) -> bool {
        self.cleaning
    }

    /// The last finished scan.
    pub fn scan(&self) -> Option<&StorageScan> {
        self.scan.as_ref()
    }

    /// The scanned prefixes, ordered by total size ([`Self::size_order`]).
    pub fn sorted_prefixes(&self) -> Vec<&PrefixRow> {
        let mut rows: Vec<&PrefixRow> = self
            .scan
            .as_ref()
            .map(|scan| scan.prefixes.iter().collect())
            .unwrap_or_default();
        rows.sort_by(|a, b| match self.order {
            SizeOrder::LargestFirst => b.total_bytes.cmp(&a.total_bytes),
            SizeOrder::SmallestFirst => a.total_bytes.cmp(&b.total_bytes),
        });
        rows
    }

    /// The prefix table's size order.
    pub fn size_order(&self) -> SizeOrder {
        self.order
    }

    /// The cleanup targets of the last scan, largest first.
    pub fn targets(&self) -> Vec<&CleanupTarget> {
        let mut targets: Vec<&CleanupTarget> = self
            .scan
            .as_ref()
            .map(|scan| scan.targets.iter().collect())
            .unwrap_or_default();
        targets.sort_by_key(|target| std::cmp::Reverse(target.bytes));
        targets
    }

    /// Bytes every target of the last scan would free.
    pub fn reclaimable_bytes(&self) -> u64 {
        self.targets().iter().map(|target| target.bytes).sum()
    }

    /// Whether `target_path` is selected.
    pub fn is_selected(&self, target_path: &str) -> bool {
        self.selected.contains(target_path)
    }

    /// The selected targets, largest first.
    pub fn selected_targets(&self) -> Vec<&CleanupTarget> {
        self.targets()
            .into_iter()
            .filter(|target| self.selected.contains(&target.target_path))
            .collect()
    }

    /// Bytes the selected targets would free.
    pub fn selected_bytes(&self) -> u64 {
        self.selected_targets()
            .iter()
            .map(|target| target.bytes)
            .sum()
    }

    /// Whether more targets are selected than one cleanup may delete
    /// ([`MAX_CLEANUP_TARGETS`]).
    pub fn selection_too_large(&self) -> bool {
        self.selected_targets().len() > MAX_CLEANUP_TARGETS
    }

    /// Whether "Remove selected" may open the confirmation.
    pub fn can_request_cleanup(&self) -> bool {
        !self.is_busy()
            && self.confirm.is_none()
            && !self.selected.is_empty()
            && !self.selection_too_large()
    }

    /// The open confirmation, if any.
    pub fn confirm(&self) -> Option<&CleanupConfirm> {
        self.confirm.as_ref()
    }

    /// The last cleanup's result.
    pub fn outcome(&self) -> Option<&CleanupOutcome> {
        self.outcome.as_ref()
    }

    /// The last scan or cleanup error (sanitized by the service).
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// A neutral status line (for example a cancelled scan).
    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    /// The cleanup history.
    pub fn history(&self) -> &History {
        &self.history
    }

    /// Whether cleanups are recorded: `false` when the metadata database
    /// is unavailable (cleanup still works, unrecorded).
    pub fn records_history(&self) -> bool {
        !matches!(self.history, History::Unavailable)
    }

    fn start_scan(&mut self) -> Vec<StorageEffect> {
        if self.is_busy() {
            return Vec::new();
        }
        self.phase = ScanPhase::Scanning;
        self.error = None;
        self.notice = None;
        vec![StorageEffect::Scan]
    }

    fn scanned(&mut self, result: Result<StorageScan, ServiceError>) -> Vec<StorageEffect> {
        if self.phase == ScanPhase::Idle {
            return Vec::new();
        }
        self.phase = ScanPhase::Idle;
        match result {
            Ok(scan) => {
                let present: BTreeSet<&str> = scan
                    .targets
                    .iter()
                    .map(|target| target.target_path.as_str())
                    .collect();
                self.selected.retain(|path| present.contains(path.as_str()));
                self.scan = Some(scan);
            }
            Err(error) if error.kind == ServiceErrorKind::Cancelled => {
                self.notice = Some("Scan cancelled.".to_owned());
            }
            Err(error) => self.error = Some(error.message),
        }
        Vec::new()
    }

    fn request_cleanup(&mut self) -> Vec<StorageEffect> {
        if !self.can_request_cleanup() {
            return Vec::new();
        }
        let targets: Vec<CleanupTarget> = self.selected_targets().into_iter().cloned().collect();
        if targets.is_empty() {
            return Vec::new();
        }
        self.confirm_seq += 1;
        self.confirm = Some(CleanupConfirm {
            total_bytes: targets.iter().map(|target| target.bytes).sum(),
            targets,
            records_history: self.records_history(),
            seq: self.confirm_seq,
        });
        Vec::new()
    }

    fn answer_cleanup(&mut self, confirmed: bool) -> Vec<StorageEffect> {
        let Some(confirm) = self.confirm.take() else {
            return Vec::new();
        };
        if !confirmed || self.is_busy() {
            return Vec::new();
        }
        self.cleaning = true;
        self.error = None;
        self.notice = None;
        self.outcome = None;
        vec![StorageEffect::Cleanup(confirm.targets)]
    }

    fn cleaned_up(&mut self, result: Result<CleanupOutcome, ServiceError>) -> Vec<StorageEffect> {
        if !self.cleaning {
            return Vec::new();
        }
        self.cleaning = false;
        match result {
            Ok(outcome) => {
                self.outcome = Some(outcome);
                self.selected.clear();
                // Classic rescans after a cleanup; the history gains rows.
                self.phase = ScanPhase::Scanning;
                vec![StorageEffect::Scan, StorageEffect::LoadHistory]
            }
            Err(error) => {
                self.error = Some(error.message);
                Vec::new()
            }
        }
    }
}

impl ViewModel for PrefixStorageModel {
    type Intent = StorageIntent;
    type Effect = StorageEffect;

    fn reduce(&mut self, intent: StorageIntent) -> Vec<StorageEffect> {
        match intent {
            StorageIntent::Mount => {
                if self.mounted {
                    return Vec::new();
                }
                self.mounted = true;
                self.history = History::Loading;
                vec![StorageEffect::LoadHistory]
            }
            StorageIntent::Scan => self.start_scan(),
            StorageIntent::CancelScan => {
                if self.phase != ScanPhase::Scanning {
                    return Vec::new();
                }
                self.phase = ScanPhase::Cancelling;
                vec![StorageEffect::CancelScan]
            }
            StorageIntent::Scanned(result) => self.scanned(result),
            StorageIntent::ToggleTarget(path) => {
                let known = self
                    .scan
                    .as_ref()
                    .is_some_and(|scan| scan.targets.iter().any(|t| t.target_path == path));
                if known && !self.selected.remove(&path) {
                    self.selected.insert(path);
                }
                Vec::new()
            }
            StorageIntent::SelectAll => {
                self.selected = self
                    .targets()
                    .iter()
                    .map(|target| target.target_path.clone())
                    .collect();
                Vec::new()
            }
            StorageIntent::ClearSelection => {
                self.selected.clear();
                Vec::new()
            }
            StorageIntent::ToggleSizeOrder => {
                self.order = self.order.flipped();
                Vec::new()
            }
            StorageIntent::RequestCleanup => self.request_cleanup(),
            StorageIntent::AnswerCleanup(confirmed) => self.answer_cleanup(confirmed),
            StorageIntent::CleanedUp(result) => self.cleaned_up(result),
            StorageIntent::HistoryLoaded(result) => {
                self.history = match result {
                    Ok(history) => history,
                    Err(error) => History::Failed(error.message),
                };
                Vec::new()
            }
        }
    }
}

#[cfg(test)]
mod tests;
