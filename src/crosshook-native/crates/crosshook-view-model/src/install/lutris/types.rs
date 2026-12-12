//! The data of the Lutris import view-model: the preview rows as the UI sees
//! them (Classic's display fields, never the mapped profile), the import's
//! progress and result, the stage, and the intents and effects of
//! [`super::LutrisImportModel`].

use super::plural;
use crate::profile::editor::{PickerSpec, PickerTarget};
use crate::ServiceError;

/// The directory chooser a missing Lutris root asks for (Classic
/// `chooseDirectory('Select Lutris config directory', 'sandbox')`).
pub const DIRECTORY_PICKER: PickerSpec = PickerSpec {
    title: "Select Lutris config directory",
    target: PickerTarget::Directory,
    recent: None,
};

/// Classic's text when the directory prepare still found no library and its
/// preview carried no diagnostics.
pub const ROOT_NOT_FOUND: &str = "Lutris library directory was not found.";

/// Classic's text for a preview without entries.
pub const EMPTY_LIST_MESSAGE: &str = "No Lutris games were found in the selected directory.";

/// Classic's text for a failed row whose result carries no error.
pub const UNKNOWN_ERROR: &str = "Unknown error";

/// Classic's `formatMappedSummary` when no mapped field is set.
pub const NO_MAPPED_FIELDS: &str = "No mapped fields";

/// The separator Classic joins mapped fields and warnings with.
const SEPARATOR: &str = " \u{b7} ";

/// One Lutris game as the preview lists it: Classic's display fields of the
/// backend entry. The mapped `GameProfile` stays opaque in the bridge, which
/// maps the row's index back to the backend entry when the import starts.
/// Every path is the backend's text, shown verbatim; empty means unset.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LutrisImportEntry {
    /// The game config file the row was read from; the row's identity.
    pub source_path: String,
    /// The unique profile name the import would write.
    pub suggested_name: String,
    /// The game's display name.
    pub game_name: String,
    /// The Lutris runner (`wine`, `proton`, ...).
    pub runner: String,
    /// The mapped `launch.method`.
    pub launch_method: String,
    /// The mapped `game.executable_path`.
    pub executable_path: String,
    /// The mapped `runtime.prefix_path`.
    pub prefix_path: String,
    /// The mapped `runtime.proton_path`.
    pub proton_path: String,
    /// Why the mapping is incomplete or lossy.
    pub warnings: Vec<String>,
    /// Whether the import may write the row; the others are listed as
    /// "Not importable" and can never be selected.
    pub importable: bool,
}

impl LutrisImportEntry {
    /// Classic `formatMappedSummary`: the set mapped fields as
    /// `Label: value`, joined with a middle dot, or `No mapped fields`.
    #[must_use]
    pub fn mapped_summary(&self) -> String {
        let fields = [
            ("Launch", &self.launch_method),
            ("Exe", &self.executable_path),
            ("Prefix", &self.prefix_path),
            ("Proton", &self.proton_path),
        ];
        let mut summary = String::new();
        for (label, value) in fields {
            if value.is_empty() {
                continue;
            }
            if !summary.is_empty() {
                summary.push_str(SEPARATOR);
            }
            summary.push_str(label);
            summary.push_str(": ");
            summary.push_str(value);
        }
        if summary.is_empty() {
            summary.push_str(NO_MAPPED_FIELDS);
        }
        summary
    }

    /// The row's second line: suggested name and runner (Classic
    /// `{suggested_name} · {runner}`).
    #[must_use]
    pub fn subtitle(&self) -> String {
        format!("{}{SEPARATOR}{}", self.suggested_name, self.runner)
    }

    /// The warnings on one line, as Classic shows them.
    #[must_use]
    pub fn warnings_text(&self) -> String {
        self.warnings.join(SEPARATOR)
    }
}

/// A prepare result as the UI sees it: the backend's preview with the rows
/// reduced to their display fields.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LutrisImportPreview {
    /// The games found, in the backend's order; the index of a row is its
    /// identity for selection and the import request.
    pub entries: Vec<LutrisImportEntry>,
    /// The Lutris library directory that was scanned; `None` when none was
    /// found, whatever the entries say.
    pub lutris_root: Option<String>,
    /// What the scan could not read; shown above the rows.
    pub diagnostics: Vec<String>,
}

impl LutrisImportPreview {
    /// The error of a preview without a root (Classic
    /// `preview.diagnostics.join(' ') || 'Lutris library directory was not
    /// found.'`): the diagnostics joined by spaces, or the fallback text when
    /// there is none.
    #[must_use]
    pub fn missing_root_error(&self) -> String {
        if self.diagnostics.is_empty() {
            return ROOT_NOT_FOUND.to_owned();
        }
        self.diagnostics.join(" ")
    }
}

/// One progress snapshot of an import (the latest one wins). `current` and
/// `total` share one unit within a job; a `total` of `None` or `0` makes the
/// bar indeterminate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LutrisImportProgress {
    /// Units done so far.
    pub current: u64,
    /// Units in the whole job, when known.
    pub total: Option<u64>,
    /// Latest per-entry status: an outcome and profile name, never a path.
    pub message: Option<String>,
}

impl LutrisImportProgress {
    /// Percent done, when the total is known and positive; `current` above
    /// the total reads as `100`.
    #[must_use]
    pub fn percent(&self) -> Option<u8> {
        let total = self.total.filter(|total| *total > 0)?;
        let percent = self.current.min(total).saturating_mul(100) / total;
        u8::try_from(percent).ok()
    }
}

/// What the import's progress bar shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LutrisProgressBar {
    /// No bar (Classic hides it for fewer than three profiles).
    Hidden,
    /// A bar without a known total.
    Indeterminate,
    /// A bar at this percent.
    Determinate(u8),
}

/// How much of the importable list is selected; the Select All checkbox's
/// three states.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LutrisSelection {
    /// No importable row is selected (also when there is none).
    None,
    /// Some, but not all.
    Partial,
    /// Every importable row (Classic requires at least one).
    All,
}

/// How one imported entry ended (the backend's `LutrisImportOutcome`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LutrisImportOutcome {
    /// Written as a profile; the row names it.
    Imported,
    /// Not written: the entry was not importable.
    Skipped,
    /// Not written; see the error.
    Failed,
}

/// One entry's outcome, as the UI sees it: the row's identity and label plus
/// the backend's result fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LutrisImportEntryResult {
    /// The entry's `source_path`; the row's identity.
    pub source_path: String,
    /// The entry's game name; the failed-row label.
    pub game_name: String,
    /// How it ended.
    pub outcome: LutrisImportOutcome,
    /// The profile written, when one was.
    pub profile_name: Option<String>,
    /// Where it was written, when known.
    pub profile_path: Option<String>,
    /// Why it was skipped or failed; path-free text.
    pub error: Option<String>,
}

/// The terminal result of an import, as the UI sees it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LutrisImportResult {
    /// One row per imported entry, in request order.
    pub results: Vec<LutrisImportEntryResult>,
    /// Entries written, as counted by the service.
    pub imported_count: usize,
    /// Entries skipped, as counted by the service.
    pub skipped_count: usize,
    /// Entries that failed, as counted by the service.
    pub failed_count: usize,
}

impl LutrisImportResult {
    /// The results stage's summary (Classic's status block): the headline,
    /// the optional failed and skipped counts, and the failed rows.
    #[must_use]
    pub fn summary(&self) -> LutrisImportSummary {
        LutrisImportSummary {
            headline: format!("{} imported.", plural(self.imported_count, "profile")),
            failed: (self.failed_count > 0).then(|| format!("{} failed.", self.failed_count)),
            skipped: (self.skipped_count > 0).then(|| format!("{} skipped.", self.skipped_count)),
            failures: self
                .results
                .iter()
                .filter(|row| row.outcome == LutrisImportOutcome::Failed)
                .map(|row| LutrisImportFailure {
                    game_name: row.game_name.clone(),
                    error: row
                        .error
                        .clone()
                        .unwrap_or_else(|| UNKNOWN_ERROR.to_owned()),
                })
                .collect(),
        }
    }

    /// Classic's page notice when the modal closes on this result:
    /// `Imported 2 Lutris profiles (1 skipped) (1 failed).`, the skipped and
    /// failed parts only when non-zero.
    #[must_use]
    pub fn page_notice(&self) -> String {
        let mut notice = format!("Imported {}", plural(self.imported_count, "Lutris profile"));
        if self.skipped_count > 0 {
            notice.push_str(&format!(" ({} skipped)", self.skipped_count));
        }
        if self.failed_count > 0 {
            notice.push_str(&format!(" ({} failed)", self.failed_count));
        }
        notice.push('.');
        notice
    }
}

/// The results stage's summary, as Classic's status block shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LutrisImportSummary {
    /// `2 profiles imported.` (Classic prefixes a check mark).
    pub headline: String,
    /// `1 failed.`, when any entry failed.
    pub failed: Option<String>,
    /// `3 skipped.`, when any entry was skipped.
    pub skipped: Option<String>,
    /// The failed rows, in result order.
    pub failures: Vec<LutrisImportFailure>,
}

/// One failed row of the results stage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LutrisImportFailure {
    /// The entry's game name.
    pub game_name: String,
    /// The service's error, or `Unknown error` when it gave none.
    pub error: String,
}

/// Where the flow is. The modal is open in [`Self::Selecting`],
/// [`Self::Importing`] and [`Self::Results`]; the page button is busy in
/// [`Self::Preparing`], [`Self::Picking`] and [`Self::Importing`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum LutrisImportStage {
    /// Closed: nothing in flight. A failed prepare leaves its error here,
    /// on the page.
    #[default]
    Idle,
    /// A prepare is in flight (the automatic one, or for a picked directory).
    Preparing,
    /// The directory chooser is open.
    Picking,
    /// The rows are shown and selected; a failed import returns here with
    /// its error.
    Selecting,
    /// The import was started and has not reported its result; there is no
    /// cancel, and the modal cannot close.
    Importing,
    /// The import reported its result.
    Results,
}

/// The actions and results the flow is fed with. Every answer echoes the
/// `request` of the effect it belongs to; the model ignores any other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LutrisImportIntent {
    /// Import from Lutris was pressed: clear the page texts and prepare the
    /// discovered default root.
    Open,
    /// A `Prepare` effect answered.
    Prepared {
        /// The request the answer belongs to.
        request: u64,
        /// The preview, or why the scan failed.
        result: Result<LutrisImportPreview, ServiceError>,
    },
    /// The directory chooser answered. `Ok(None)` and an empty path are a
    /// cancelled chooser.
    DirectoryPicked {
        /// The request the answer belongs to.
        request: u64,
        /// The picked directory, or why the chooser failed.
        result: Result<Option<String>, ServiceError>,
    },
    /// A row's checkbox changed. Only an importable row of the open preview
    /// can be selected, and only while selecting.
    SetRowChecked {
        /// The row's index in the preview.
        index: usize,
        /// The checkbox's new state.
        checked: bool,
    },
    /// Select All changed: selects every importable row, or clears them all
    /// when they are all selected (Classic `handleSelectAll`).
    ToggleSelectAll,
    /// Import was pressed: starts the import of the selected rows.
    ConfirmImport,
    /// Progress of an import arrived.
    Progress {
        /// The `StartImport` request the snapshot belongs to.
        request: u64,
        /// The snapshot.
        progress: LutrisImportProgress,
    },
    /// A `StartImport` effect answered with its terminal result.
    ImportFinished {
        /// The request the answer belongs to.
        request: u64,
        /// The result, or why nothing was written.
        result: Result<LutrisImportResult, ServiceError>,
    },
    /// The modal was asked to close (Close, Cancel, Escape or B). Ignored
    /// while an import is in flight and while no modal is open.
    Close,
}

/// The service calls and modal changes the flow needs, as data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LutrisImportEffect {
    /// Scans a Lutris library: the picked `directory`, or the discovered
    /// default root when `None`.
    Prepare {
        /// Identifies the request so a late answer is ignored.
        request: u64,
        /// The directory to scan, if the user picked one.
        directory: Option<String>,
    },
    /// Opens the directory chooser for the Lutris config directory.
    PickDirectory {
        /// Identifies the request so a late answer is ignored.
        request: u64,
        /// The chooser to open.
        picker: PickerSpec,
    },
    /// Show the import modal (the preview is ready).
    OpenModal,
    /// Import the preview rows at `indices`, ascending. The bridge maps each
    /// index to the backend entry of the preview it converted; progress and
    /// the result come back under `request`.
    StartImport {
        /// The job identity of this import.
        request: u64,
        /// Indices into the preview's entries, in source order.
        indices: Vec<usize>,
    },
    /// Hide the import modal.
    CloseModal,
}
