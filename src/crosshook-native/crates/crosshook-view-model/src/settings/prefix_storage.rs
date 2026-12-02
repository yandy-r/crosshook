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
use std::rc::Rc;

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
    /// Selects the largest targets, up to [`MAX_CLEANUP_TARGETS`].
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
    /// The scan's prefixes in [`Self::size_order`], computed once per scan
    /// or order change so drawing never re-sorts or deep-copies them.
    sorted: Rc<Vec<PrefixRow>>,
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
    pub fn sorted_prefixes(&self) -> Rc<Vec<PrefixRow>> {
        self.sorted.clone()
    }

    /// The prefix table's size order.
    pub fn size_order(&self) -> SizeOrder {
        self.order
    }

    /// The cleanup targets of the last scan, largest first.
    pub fn targets(&self) -> &[CleanupTarget] {
        self.scan
            .as_ref()
            .map_or(&[], |scan| scan.targets.as_slice())
    }

    /// Whether `target` is a stale staged trainer inside a prefix that is
    /// itself an orphan target: deleting the orphan deletes it too.
    pub fn is_nested_in_orphan(&self, target: &CleanupTarget) -> bool {
        target.kind == CleanupKind::StaleStagedTrainer
            && self.targets().iter().any(|other| {
                other.kind == CleanupKind::OrphanPrefix && other.prefix_path == target.prefix_path
            })
    }

    /// Whether `target` is deleted anyway by a selected orphan prefix, so
    /// it is neither listed nor counted on its own.
    pub fn is_covered(&self, target: &CleanupTarget) -> bool {
        target.kind == CleanupKind::StaleStagedTrainer
            && self.targets().iter().any(|other| {
                other.kind == CleanupKind::OrphanPrefix
                    && other.prefix_path == target.prefix_path
                    && self.selected.contains(&other.target_path)
            })
    }

    /// Bytes every target of the last scan would free (an orphan's nested
    /// stale trainers are part of its size, counted once).
    pub fn reclaimable_bytes(&self) -> u64 {
        self.targets()
            .iter()
            .filter(|target| !self.is_nested_in_orphan(target))
            .map(|target| target.bytes)
            .sum()
    }

    /// Whether `target_path` is selected.
    pub fn is_selected(&self, target_path: &str) -> bool {
        self.selected.contains(target_path)
    }

    /// The selected targets, largest first, without those a selected
    /// orphan prefix already covers.
    pub fn selected_targets(&self) -> Vec<&CleanupTarget> {
        self.targets()
            .iter()
            .filter(|target| self.selected.contains(&target.target_path))
            .filter(|target| !self.is_covered(target))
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

    /// Whether cleanups are known to be recorded: only once the history
    /// was read from the metadata database.
    pub fn records_history(&self) -> bool {
        matches!(self.history, History::Rows(_))
    }

    /// Whether the metadata database is unavailable (cleanup still works,
    /// unrecorded).
    pub fn history_unavailable(&self) -> bool {
        matches!(self.history, History::Unavailable)
    }

    fn resort(&mut self) {
        let mut rows = self
            .scan
            .as_ref()
            .map(|scan| scan.prefixes.clone())
            .unwrap_or_default();
        match self.order {
            SizeOrder::LargestFirst => rows.sort_by_key(|row| std::cmp::Reverse(row.total_bytes)),
            SizeOrder::SmallestFirst => rows.sort_by_key(|row| row.total_bytes),
        }
        self.sorted = Rc::new(rows);
    }

    /// Selects targets largest first, up to [`MAX_CLEANUP_TARGETS`] that a
    /// cleanup would list (covered stale trainers do not count).
    fn select_largest(&mut self) {
        self.selected.clear();
        let paths: Vec<String> = self
            .targets()
            .iter()
            .map(|target| target.target_path.clone())
            .collect();
        for path in paths {
            if self.selected_targets().len() >= MAX_CLEANUP_TARGETS {
                break;
            }
            self.selected.insert(path);
        }
    }

    fn start_scan(&mut self) -> Vec<StorageEffect> {
        if self.is_busy() || self.confirm.is_some() {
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
            Ok(mut scan) => {
                scan.targets
                    .sort_by_key(|target| std::cmp::Reverse(target.bytes));
                let present: BTreeSet<&str> = scan
                    .targets
                    .iter()
                    .map(|target| target.target_path.as_str())
                    .collect();
                self.selected.retain(|path| present.contains(path.as_str()));
                self.scan = Some(scan);
                self.resort();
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
                // The old scan lists deleted paths: drop it until the rescan.
                self.scan = None;
                self.resort();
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
                self.select_largest();
                Vec::new()
            }
            StorageIntent::ClearSelection => {
                self.selected.clear();
                Vec::new()
            }
            StorageIntent::ToggleSizeOrder => {
                self.order = self.order.flipped();
                self.resort();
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
