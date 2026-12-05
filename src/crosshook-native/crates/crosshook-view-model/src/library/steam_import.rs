//! The Library's Import from Steam flow ([`SteamImportModel`]), the native
//! counterpart of Classic `useSteamImportFlow.ts`, `useSteamLibraryImport.ts`
//! and `SteamImportModal.tsx` (parity oracle).
//!
//! ```text
//! Idle ─Open─▶ Scanning ─scanned─▶ Reviewing ─Confirm─▶ Importing ─Ok─▶ Results ─Close─▶ Idle
//!                                   ▲   │ Close → Idle      │ Err
//!                                   │   ▼                   │
//!                                   └───────────────────────┘ (error shown, selection kept)
//! ```
//!
//! - **Open** starts a scan and opens the dialog. A failed scan still lands
//!   in [`SteamImportStage::Reviewing`], with no rows and the error shown, so
//!   the user can read it and close (Classic keeps the dialog open).
//! - **Rows** are addressed by App ID. Games that already have a profile are
//!   shown as imported and can never be selected; a finished scan selects
//!   every other game (Classic `useState(() => new Set(selectableIds))`).
//! - **Import** emits [`SteamImportEffect::Import`] with the selected App IDs
//!   in scan order, and nothing starts twice. A failed import returns to the
//!   review with the selection kept and the error shown, so the user can
//!   retry. A `Cancelled` error shows nothing (crate rule).
//! - **Requests.** One counter issues the id of every scan and import; an
//!   answer only applies while its request is awaited, so an answer from a
//!   dialog that was closed (or a duplicate) never replaces newer state.
//! - **No cancel.** While importing, Close (Cancel, Escape, B, the backdrop)
//!   is ignored; Classic disables Cancel and ignores Escape too. Closing at
//!   any other stage drops the dialog state.
//!
//! Profiles are written by the backend through `ProfileWriter`, which emits
//! the `profiles-changed` event the Library already reloads on, so the flow
//! needs no refresh effect. All state here is runtime-only; nothing persists.

mod reducer;
mod select;
mod types;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_announce;

pub use types::{
    SteamGame, SteamImportAnnouncement, SteamImportEffect, SteamImportFailure, SteamImportIntent,
    SteamImportResult, SteamImportStage, SteamImportSummary, SteamImportedProfile, SteamScan,
    SteamSkipReason, SteamSkippedApp, NO_GAMES_FOUND, NO_IMPORTABLE_GAMES, SCANNING_TEXT, TITLE,
};

use std::collections::BTreeSet;

/// `count` followed by `noun`, pluralized the Classic way (`1`, else `s`).
pub(crate) fn plural(count: usize, noun: &str) -> String {
    if count == 1 {
        format!("{count} {noun}")
    } else {
        format!("{count} {noun}s")
    }
}

/// The Import from Steam dialog: the scan and import requests, the scan
/// result with its selection, and the import result.
#[derive(Debug, Clone, Default)]
pub struct SteamImportModel {
    stage: SteamImportStage,
    /// The last id issued; survives a close, so an answer from an earlier
    /// opening never matches a later request.
    next_request: u64,
    /// The scan in flight.
    scan_request: Option<u64>,
    /// The import in flight.
    import_request: Option<u64>,
    scan: Option<SteamScan>,
    /// The selected App IDs; always a subset of the selectable games.
    selected: BTreeSet<String>,
    result: Option<SteamImportResult>,
    /// The scan or import error shown in the dialog.
    error: Option<String>,
}

impl SteamImportModel {
    /// A closed dialog.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The current stage.
    #[must_use]
    pub const fn stage(&self) -> SteamImportStage {
        self.stage
    }

    /// Whether the dialog is open.
    #[must_use]
    pub const fn dialog_open(&self) -> bool {
        !matches!(self.stage, SteamImportStage::Idle)
    }

    /// Whether Close (also Cancel, Escape or B) does something: the dialog
    /// is open and no import is in flight.
    #[must_use]
    pub const fn can_close(&self) -> bool {
        matches!(
            self.stage,
            SteamImportStage::Scanning | SteamImportStage::Reviewing | SteamImportStage::Results
        )
    }

    /// The finished scan, if any.
    #[must_use]
    pub fn scan(&self) -> Option<&SteamScan> {
        self.scan.as_ref()
    }

    /// The scan's importable games in scan order; empty before a scan.
    #[must_use]
    pub fn games(&self) -> &[SteamGame] {
        self.scan.as_ref().map_or(&[], |scan| scan.games.as_slice())
    }

    /// The apps the scan left out, with their reasons.
    #[must_use]
    pub fn skipped(&self) -> &[SteamSkippedApp] {
        self.scan
            .as_ref()
            .map_or(&[], |scan| scan.skipped.as_slice())
    }

    /// The scan's diagnostics.
    #[must_use]
    pub fn diagnostics(&self) -> &[String] {
        self.scan
            .as_ref()
            .map_or(&[], |scan| scan.diagnostics.as_slice())
    }

    /// The scan or import error shown in the dialog.
    #[must_use]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// The import result once the import reported it.
    #[must_use]
    pub fn result(&self) -> Option<&SteamImportResult> {
        self.result.as_ref()
    }

    /// The import in flight, if any.
    #[must_use]
    pub const fn import_request(&self) -> Option<u64> {
        self.import_request
    }
}
