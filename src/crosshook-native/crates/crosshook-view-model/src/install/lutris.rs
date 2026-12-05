//! The Lutris import flow's state machine ([`LutrisImportModel`]), the native
//! counterpart of Classic `useLutrisImport.ts`, `LutrisImportModal.tsx` and
//! the `handleImportFromLutris` / `handleCloseLutrisImportModal` handlers of
//! `CommunityBrowser.tsx` (parity oracle).
//!
//! ```text
//! Idle ─Open─▶ Preparing{auto} ─root─▶ Selecting ─Confirm─▶ Importing ─result─▶ Results ─Close─▶ Idle
//!                  │ no root          ▲   │ Err            │   ▲                          │
//!                  ▼                  │   └────────────────┘   │ an answer of any other   │ keeps the
//!               Picking ─picked(dir)─▶ Preparing{dir} ─root───┘  request is ignored       │ page notice
//!                  │ cancelled → Idle (no error)      │ no root
//!                  │ error → Idle (page error)         ▼
//!                                                Idle (page error)
//! ```
//!
//! - **Open** clears the page texts and prepares the discovered default
//!   root. A preview without a root asks for the directory once; a cancelled
//!   chooser is a silent return to idle, a picked directory prepares again,
//!   and a second missing root is the page error (the joined diagnostics, or
//!   Classic's fallback). A preview with a root opens the modal with every
//!   importable row selected (Classic `useState(() => importable)`).
//! - **Rows** are addressed by their index in the preview. Only importable
//!   rows can be selected; Select All flips between all and none of them.
//!   Confirm emits [`LutrisImportEffect::StartImport`] with the selected
//!   indices, ascending, and nothing starts twice.
//! - **Requests.** One counter issues the id of every prepare, chooser and
//!   import; an answer only applies while its request is awaited, so a late
//!   or duplicate answer never replaces newer state. The import's id is its
//!   job identity: progress and the result must carry it, and progress only
//!   moves forward within a job.
//! - **No cancel.** While importing, Close is ignored and the selection is
//!   frozen; a failed start returns to the selection with the error shown,
//!   so the user can retry. A `Cancelled` error shows nothing (crate rule).
//! - **Closing** on a result emits [`LutrisImportEffect::CloseModal`] and
//!   keeps Classic's page notice; closing the selection keeps an import
//!   error as the page error.
//!
//! All state is runtime-only; nothing persists.

mod reducer;
mod select;
mod types;

#[cfg(test)]
mod tests;

pub use types::{
    LutrisImportEffect, LutrisImportEntry, LutrisImportEntryResult, LutrisImportFailure,
    LutrisImportIntent, LutrisImportOutcome, LutrisImportPreview, LutrisImportProgress,
    LutrisImportResult, LutrisImportStage, LutrisImportSummary, LutrisProgressBar, LutrisSelection,
    DIRECTORY_PICKER, EMPTY_LIST_MESSAGE, NO_MAPPED_FIELDS, ROOT_NOT_FOUND, UNKNOWN_ERROR,
};

use std::collections::BTreeSet;

use types::LutrisImportStage as S;

/// The page button's texts (Classic `CommunityProfilesSection`): the idle
/// label, then the busy one.
pub const BUTTON_LABEL: &str = "Import from Lutris";
const BUSY_BUTTON_LABEL: &str = "Scanning Lutris\u{2026}";

/// `count` followed by `noun`, pluralized the Classic way (`1`, else `s`).
fn plural(count: usize, noun: &str) -> String {
    if count == 1 {
        format!("{count} {noun}")
    } else {
        format!("{count} {noun}s")
    }
}

/// The Lutris import flow: the page texts, the prepare and chooser requests,
/// the open preview with its selection, and the import in flight or done.
#[derive(Debug, Clone)]
pub struct LutrisImportModel {
    stage: LutrisImportStage,
    /// The last id issued; survives a close, so an answer from an earlier
    /// opening never matches a later request.
    next_request: u64,
    /// The prepare in flight and which kind it is.
    prepare: Option<(u64, PrepareKind)>,
    /// The chooser in flight.
    pick: Option<u64>,
    /// The import in flight; its job identity for progress and the result.
    import: Option<u64>,
    preview: Option<LutrisImportPreview>,
    /// Indices of the importable and of the skipped rows (cached).
    importable: Vec<usize>,
    skipped: Vec<usize>,
    /// The selected importable indices, ascending.
    selected: BTreeSet<usize>,
    /// The latest progress snapshot of the import in flight.
    progress: Option<LutrisImportProgress>,
    result: Option<LutrisImportResult>,
    summary: Option<LutrisImportSummary>,
    /// The prepare error while the modal is closed, the import error while
    /// it is open on the selection.
    error: Option<String>,
    /// The page notice of the import that just closed on its result.
    notice: Option<String>,
}

/// Which prepare is in flight: the automatic one, or the one for the
/// directory the user picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PrepareKind {
    Automatic,
    Directory,
}

impl Default for LutrisImportModel {
    fn default() -> Self {
        Self::new()
    }
}

impl LutrisImportModel {
    /// A closed flow with no texts.
    #[must_use]
    pub fn new() -> Self {
        Self {
            stage: S::Idle,
            next_request: 0,
            prepare: None,
            pick: None,
            import: None,
            preview: None,
            importable: Vec::new(),
            skipped: Vec::new(),
            selected: BTreeSet::new(),
            progress: None,
            result: None,
            summary: None,
            error: None,
            notice: None,
        }
    }

    /// The current stage.
    #[must_use]
    pub const fn stage(&self) -> LutrisImportStage {
        self.stage
    }

    /// Whether a prepare, the chooser or an import is in flight: the page
    /// button is disabled and reads "Scanning Lutris\u{2026}".
    #[must_use]
    pub const fn is_busy(&self) -> bool {
        matches!(self.stage, S::Preparing | S::Picking | S::Importing)
    }

    /// Whether the import modal is open.
    #[must_use]
    pub const fn modal_open(&self) -> bool {
        matches!(self.stage, S::Selecting | S::Importing | S::Results)
    }

    /// Whether Close (also Cancel, Escape or B) does something: the modal is
    /// open and no import is in flight. There is no cancel.
    #[must_use]
    pub const fn can_close(&self) -> bool {
        matches!(self.stage, S::Selecting | S::Results)
    }

    /// The page button's label.
    #[must_use]
    pub const fn button_label(&self) -> &'static str {
        if self.is_busy() {
            BUSY_BUTTON_LABEL
        } else {
            BUTTON_LABEL
        }
    }

    /// The open preview.
    #[must_use]
    pub fn preview(&self) -> Option<&LutrisImportPreview> {
        self.preview.as_ref()
    }

    /// The preview's rows in source order; empty while no modal is open.
    #[must_use]
    pub fn entries(&self) -> &[LutrisImportEntry] {
        self.preview
            .as_ref()
            .map_or(&[], |preview| preview.entries.as_slice())
    }

    /// The scan diagnostics shown above the rows.
    #[must_use]
    pub fn diagnostics(&self) -> &[String] {
        self.preview
            .as_ref()
            .map_or(&[], |preview| preview.diagnostics.as_slice())
    }

    /// The scanned Lutris library directory.
    #[must_use]
    pub fn lutris_root(&self) -> Option<&str> {
        self.preview
            .as_ref()
            .and_then(|preview| preview.lutris_root.as_deref())
    }

    /// The error: a failed prepare while the modal is closed (the page
    /// banner), a failed import while it is open on the selection.
    #[must_use]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Classic's page notice after the modal closed on a result, until the
    /// next Open.
    #[must_use]
    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    /// The latest progress snapshot of the import in flight.
    #[must_use]
    pub fn progress(&self) -> Option<&LutrisImportProgress> {
        self.progress.as_ref()
    }

    /// The terminal result once the import reported it.
    #[must_use]
    pub fn result(&self) -> Option<&LutrisImportResult> {
        self.result.as_ref()
    }

    /// The import's job identity while it is in flight; progress and the
    /// result carry it.
    #[must_use]
    pub const fn import_request(&self) -> Option<u64> {
        self.import
    }
}
