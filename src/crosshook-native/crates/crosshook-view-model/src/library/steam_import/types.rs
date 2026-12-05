//! The data of the Import from Steam view-model: the scan and import results
//! as the dialog sees them (display fields only, never paths), the stage, and
//! the intents and effects of [`super::SteamImportModel`].

use crate::ServiceError;

/// The dialog's title (Classic `Import from Steam`).
pub const TITLE: &str = "Import from Steam";
/// Classic's line while the scan runs.
pub const SCANNING_TEXT: &str = "Scanning Steam libraries\u{2026}";
/// Classic's note when the scan found nothing at all.
pub const NO_GAMES_FOUND: &str = "No installed Steam games were found.";
/// Classic's note when the scan only found apps it skipped.
pub const NO_IMPORTABLE_GAMES: &str = "No importable Steam games were found.";

/// Why the scan left an installed Steam app out (the backend's
/// `SteamAppSkipReason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SteamSkipReason {
    /// A Steam tool or runtime (Proton, the Linux runtime, redistributables).
    Tool,
    /// A native Linux game; CrossHook launches Windows games.
    NativeLinux,
    /// Steam has not finished installing it.
    NotFullyInstalled,
    /// Its app manifest could not be read.
    InvalidManifest,
    /// The same App ID was already found in another library.
    Duplicate,
}

impl SteamSkipReason {
    /// Classic's `SKIP_REASON_LABELS` text.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Tool => "Steam tool or runtime",
            Self::NativeLinux => "Native Linux game",
            Self::NotFullyInstalled => "Not fully installed",
            Self::InvalidManifest => "Unreadable manifest",
            Self::Duplicate => "Duplicate install",
        }
    }
}

/// One importable game as the dialog lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SteamGame {
    /// Steam App ID; the row's identity.
    pub app_id: String,
    /// Display name from the app manifest.
    pub name: String,
    /// The profile that already owns this App ID; such a row cannot be
    /// selected.
    pub existing_profile: Option<String>,
    /// Whether one executable candidate was detected.
    pub has_executable: bool,
    /// Whether a Proton install resolved for the game.
    pub has_proton: bool,
}

impl SteamGame {
    /// Whether the row can be selected: no profile owns its App ID yet.
    #[must_use]
    pub const fn is_selectable(&self) -> bool {
        self.existing_profile.is_none()
    }

    /// The App ID line (Classic `App ID 620`).
    #[must_use]
    pub fn app_id_text(&self) -> String {
        format!("App ID {}", self.app_id)
    }

    /// The executable status chip (Classic).
    #[must_use]
    pub const fn executable_text(&self) -> &'static str {
        if self.has_executable {
            "Executable detected"
        } else {
            "Executable needs selection"
        }
    }

    /// The Proton status chip (Classic).
    #[must_use]
    pub const fn proton_text(&self) -> &'static str {
        if self.has_proton {
            "Proton found"
        } else {
            "Proton not found"
        }
    }

    /// The already-imported line, for a row with a profile.
    #[must_use]
    pub fn existing_text(&self) -> Option<String> {
        self.existing_profile
            .as_ref()
            .map(|name| format!("Already imported as {name}"))
    }

    /// The row's details as one line, for its accessible description: the
    /// App ID and either the existing profile or the two statuses (Classic
    /// `aria-describedby`).
    #[must_use]
    pub fn description(&self) -> String {
        match self.existing_text() {
            Some(existing) => format!("{}. {existing}", self.app_id_text()),
            None => format!(
                "{}. {}. {}",
                self.app_id_text(),
                self.executable_text(),
                self.proton_text()
            ),
        }
    }
}

/// An installed app the scan left out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SteamSkippedApp {
    /// App ID as read; may be empty or repeat, so never an identity.
    pub app_id: String,
    /// Manifest name, or the manifest file name.
    pub name: String,
    /// Why it is not offered.
    pub reason: SteamSkipReason,
}

/// A finished scan.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SteamScan {
    /// Importable games, in the backend's order (name, then App ID).
    pub games: Vec<SteamGame>,
    /// Apps found but not offered, in scan order.
    pub skipped: Vec<SteamSkippedApp>,
    /// Scan diagnostics, shown verbatim.
    pub diagnostics: Vec<String>,
}

/// A profile the import wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SteamImportedProfile {
    /// The game's App ID.
    pub app_id: String,
    /// The name the profile was saved under.
    pub profile_name: String,
}

/// A requested game whose profile could not be written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SteamImportFailure {
    /// The game's App ID.
    pub app_id: String,
    /// The backend's fixed, path-free text.
    pub error: String,
}

/// An import's result.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SteamImportResult {
    /// Profiles written, in request order.
    pub imported: Vec<SteamImportedProfile>,
    /// How many requested games were skipped without error (not found by the
    /// fresh scan, or imported meanwhile).
    pub skipped: usize,
    /// Games whose profile could not be written.
    pub failed: Vec<SteamImportFailure>,
}

/// What a screen reader hears for the dialog's current stage
/// ([`SteamImportModel::announcement`](super::SteamImportModel::announcement)): the text of
/// Classic's `role="status"` line, or of its `role="alert"` error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SteamImportAnnouncement {
    /// The path-free text to speak.
    pub text: String,
    /// An error, spoken at once; every status is spoken politely.
    pub assertive: bool,
}

impl SteamImportAnnouncement {
    /// A status, spoken once the screen reader is idle.
    pub fn polite(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            assertive: false,
        }
    }

    /// An error, interrupting the screen reader.
    pub fn assertive(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            assertive: true,
        }
    }
}

/// The results stage as Classic's summary block shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SteamImportSummary {
    /// `Created 1 profile, skipped 0, failed 0.`
    pub line: String,
    /// The written profiles as `(game, profile name)`; the game falls back to
    /// the App ID when the scan has no row for it.
    pub imported: Vec<(String, String)>,
    /// The failures as `(game, error)`, with the same fallback.
    pub failed: Vec<(String, String)>,
}

/// Where the flow is. The dialog is open in every stage but [`Self::Idle`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum SteamImportStage {
    /// Closed: nothing shown, nothing in flight.
    #[default]
    Idle,
    /// The scan is in flight.
    Scanning,
    /// The scan answered: its rows (or its error) are shown and selected.
    Reviewing,
    /// The import was started and has not answered; the dialog cannot close.
    Importing,
    /// The import answered with its result.
    Results,
}

/// The actions and results the flow is fed with. Every answer echoes the
/// `request` of the effect it belongs to; the model ignores any other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SteamImportIntent {
    /// Import from Steam was pressed: open the dialog and scan.
    Open,
    /// A `Scan` effect answered.
    Scanned {
        /// The request the answer belongs to.
        request: u64,
        /// The scan, or why it failed.
        result: Result<SteamScan, ServiceError>,
    },
    /// A row's checkbox changed. Only a selectable row can change, and only
    /// while reviewing.
    SetChecked {
        /// The row's App ID.
        app_id: String,
        /// The checkbox's new state.
        checked: bool,
    },
    /// Select all: every selectable row.
    SelectAll,
    /// Clear all: no row.
    ClearAll,
    /// Import was pressed: import the selected rows.
    ConfirmImport,
    /// An `Import` effect answered.
    Imported {
        /// The request the answer belongs to.
        request: u64,
        /// The result, or why nothing was written.
        result: Result<SteamImportResult, ServiceError>,
    },
    /// Close was asked (Close, Cancel, Escape, B or the backdrop). Ignored
    /// while an import is in flight and while the dialog is closed.
    Close,
}

/// The service calls the flow needs, as data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SteamImportEffect {
    /// Scan the Steam libraries (read-only).
    Scan {
        /// Identifies the request so a late answer is ignored.
        request: u64,
    },
    /// Import the games with these App IDs, in scan order. The backend scans
    /// again and builds every profile itself; only the IDs cross over.
    Import {
        /// Identifies the request so a late answer is ignored.
        request: u64,
        /// The selected App IDs.
        app_ids: Vec<String>,
    },
}
