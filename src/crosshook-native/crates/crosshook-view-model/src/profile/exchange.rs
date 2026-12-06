//! Profile file exchange and known-good marking (YAN-861): Export TOML,
//! Community export, legacy `.profile` import and Mark known-good.
//!
//! [`ProfileExchange`] runs one action at a time. Each action is a short
//! flow of effects the host executes: a file dialog
//! ([`ExchangeEffect::PickFile`]), for the import a review of what would be
//! created ([`ExchangeEffect::ReviewLegacy`]), then one service call; every
//! result comes back as an intent and ends in one [`ExchangeNotice`].
//! Favorites are not here: the toggle shares the Library's optimistic path.
//!
//! All state is runtime-only. The files are user-chosen paths outside
//! CrossHook's stores; the known-good tag is existing SQLite metadata
//! (config revisions), so without the metadata store the action is disabled
//! with Classic's text ([`KNOWN_GOOD_UNAVAILABLE`]).

use std::path::PathBuf;

use crate::file_dialog::SaveMode;

use crate::{ServiceError, ViewModel};

/// Classic's text when the metadata store is off
/// (`profile_mark_known_good` → `require_metadata`).
pub const KNOWN_GOOD_UNAVAILABLE: &str =
    "marking known-good is unavailable — metadata store is not accessible";
/// Why the profile actions are disabled without an open saved profile.
pub const NEEDS_SAVED_PROFILE: &str = "Save the profile first.";

/// One exchange action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExchangeAction {
    /// Write the saved profile as shareable TOML (Classic Preview's text).
    ExportToml,
    /// Write a community profile manifest (`.json`).
    ExportCommunity,
    /// Import a legacy `.profile` file as a new profile.
    ImportLegacy,
    /// Tag the profile's newest config revision as known-good.
    MarkKnownGood,
}

impl ExchangeAction {
    /// Button label.
    pub fn label(self) -> &'static str {
        match self {
            Self::ExportToml => "Export TOML…",
            Self::ExportCommunity => "Community Export…",
            Self::ImportLegacy => "Import Legacy…",
            Self::MarkKnownGood => "Mark Known-Good",
        }
    }

    /// Button label while the action runs.
    pub fn busy_label(self) -> &'static str {
        match self {
            Self::ExportToml | Self::ExportCommunity => "Exporting…",
            Self::ImportLegacy => "Importing…",
            Self::MarkKnownGood => "Marking…",
        }
    }

    fn needs_profile(self) -> bool {
        !matches!(self, Self::ImportLegacy)
    }
}

/// What a file dialog picks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PickKind {
    /// A file to write, proposing this name.
    Save {
        /// Proposed file name.
        suggested_name: String,
    },
    /// One existing file.
    Open,
}

/// One file dialog request, as data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickSpec {
    /// Dialog title.
    pub title: &'static str,
    /// Save or open.
    pub kind: PickKind,
    /// Filter label, e.g. `TOML profile`.
    pub filter_label: &'static str,
    /// Allowed extension, without the dot.
    pub extension: &'static str,
}

/// What a legacy import would create, for the review dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegacyReview {
    /// The file the user picked.
    pub path: PathBuf,
    /// The profile name (the file stem).
    pub name: String,
    /// `(label, value)` rows: game, trainer, launch method, Steam app.
    pub rows: Vec<(String, String)>,
    /// A profile of that name exists; the import cannot proceed.
    pub name_taken: bool,
    /// Identifies the reviewed bytes; the import refuses a changed file.
    pub fingerprint: u64,
}

/// What finished, for the toast.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExchangeNotice<P = PathBuf> {
    /// A file was written; offer "Open folder".
    Exported {
        /// Which export.
        action: ExchangeAction,
        /// The file written.
        path: P,
    },
    /// A legacy profile was imported and should open in the editor.
    Imported {
        /// The new profile.
        name: String,
    },
    /// The newest revision of `profile` is now known-good.
    MarkedKnownGood {
        /// The profile.
        profile: String,
    },
    /// The import stopped: a profile of that name exists.
    NameTaken {
        /// The taken name.
        name: String,
    },
    /// An action failed; `message` is the sanitized service text.
    Failed {
        /// Which action.
        action: ExchangeAction,
        /// Sanitized message.
        message: String,
    },
}

impl<P> ExchangeNotice<P> {
    /// Toast title.
    pub fn title(&self) -> String {
        match self {
            Self::Exported {
                action: ExchangeAction::ExportCommunity,
                ..
            } => "Community profile exported".to_owned(),
            Self::Exported { .. } => "Profile exported".to_owned(),
            Self::Imported { name } => format!("Imported ‘{name}’"),
            Self::MarkedKnownGood { profile } => format!("‘{profile}’ marked known-good"),
            Self::NameTaken { name } => format!("A profile named ‘{name}’ already exists"),
            Self::Failed { action, .. } => match action {
                ExchangeAction::ExportToml => "Profile export failed",
                ExchangeAction::ExportCommunity => "Community export failed",
                ExchangeAction::ImportLegacy => "Legacy import failed",
                ExchangeAction::MarkKnownGood => "Could not mark known-good",
            }
            .to_owned(),
        }
    }

    /// Whether this is an error toast.
    pub fn is_error(&self) -> bool {
        matches!(self, Self::Failed { .. } | Self::NameTaken { .. })
    }
}

/// User actions and service results.
#[derive(Debug, Clone, PartialEq)]
pub enum ExchangeIntent<P = PathBuf> {
    /// Start `action` on the open saved profile (`None`: no saved profile).
    Start {
        /// The action.
        action: ExchangeAction,
        /// The open saved profile.
        profile: Option<String>,
    },
    /// The dialog returned a file selection and its replacement permission.
    Picked(P, SaveMode),
    /// The dialog was closed (or could not resolve a path).
    PickCancelled,
    /// Result of [`ExchangeEffect::PreviewLegacy`].
    LegacyPreviewed(Result<LegacyReview, ServiceError>),
    /// The review dialog was answered.
    LegacyReviewed(bool),
    /// Result of the service call. Import returns the new profile name.
    Finished(Result<Option<String>, ServiceError>),
}

/// Work the host runs, as data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExchangeEffect<P = PathBuf> {
    /// Show a file dialog; answer with `Picked` or `PickCancelled`.
    PickFile(PickSpec),
    /// Read and convert the legacy file without writing.
    PreviewLegacy(P),
    /// Show the review; answer with `LegacyReviewed`.
    ReviewLegacy(LegacyReview),
    /// Import the legacy file through `ProfileWriter`, as reviewed.
    ImportLegacy {
        /// The file picked.
        path: P,
        /// From the review; a changed file is refused.
        fingerprint: u64,
    },
    /// Write `profile` as TOML to `path`.
    ExportToml {
        /// Saved profile name.
        profile: String,
        /// File selection.
        path: P,
        /// Whether an existing file can be replaced.
        mode: SaveMode,
    },
    /// Write `profile` as a community manifest to `path`.
    ExportCommunity {
        /// Saved profile name.
        profile: String,
        /// File selection.
        path: P,
        /// Whether an existing file can be replaced.
        mode: SaveMode,
    },
    /// Mark the newest revision of `profile` known-good.
    MarkKnownGood {
        /// Saved profile name.
        profile: String,
    },
    /// Show `notice` (toast; `Imported` also opens the profile).
    Notify(ExchangeNotice<P>),
}

/// The flow in progress.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Flow<P> {
    action: ExchangeAction,
    profile: Option<String>,
    /// Set once the file is chosen.
    path: Option<P>,
    /// The reviewed legacy file's fingerprint.
    fingerprint: Option<u64>,
}

/// The exchange actions' state. The picker supplies a file selection of type
/// `P`, which the model carries without interpreting its paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileExchange<P = PathBuf> {
    flow: Option<Flow<P>>,
    metadata_available: bool,
}

impl<P: Clone> Default for ProfileExchange<P> {
    fn default() -> Self {
        Self::new(true)
    }
}

impl<P: Clone> ProfileExchange<P> {
    /// Idle, with the metadata store `metadata_available`.
    pub fn new(metadata_available: bool) -> Self {
        Self {
            flow: None,
            metadata_available,
        }
    }

    /// The action in flight.
    pub fn busy(&self) -> Option<ExchangeAction> {
        self.flow.as_ref().map(|flow| flow.action)
    }

    /// Why `action` cannot start; `None` when it can. `has_saved_profile`:
    /// a saved profile is open.
    pub fn disabled_reason(
        &self,
        action: ExchangeAction,
        has_saved_profile: bool,
    ) -> Option<&'static str> {
        if action == ExchangeAction::MarkKnownGood && !self.metadata_available {
            return Some(KNOWN_GOOD_UNAVAILABLE);
        }
        if action.needs_profile() && !has_saved_profile {
            return Some(NEEDS_SAVED_PROFILE);
        }
        None
    }

    /// The button label for `action` (busy while it runs).
    pub fn label(&self, action: ExchangeAction) -> &'static str {
        if self.busy() == Some(action) {
            action.busy_label()
        } else {
            action.label()
        }
    }

    fn start(&mut self, action: ExchangeAction, profile: Option<String>) -> Vec<ExchangeEffect<P>> {
        let profile = profile.filter(|name| !name.trim().is_empty());
        if self.flow.is_some() || self.disabled_reason(action, profile.is_some()).is_some() {
            return Vec::new();
        }
        let effect = match (action, profile.as_deref()) {
            (ExchangeAction::MarkKnownGood, Some(name)) => ExchangeEffect::MarkKnownGood {
                profile: name.to_owned(),
            },
            (ExchangeAction::ImportLegacy, _) => ExchangeEffect::PickFile(PickSpec {
                title: "Import legacy profile",
                kind: PickKind::Open,
                filter_label: "Legacy profile",
                extension: "profile",
            }),
            (ExchangeAction::ExportToml, Some(name)) => ExchangeEffect::PickFile(PickSpec {
                title: "Export profile as TOML",
                kind: PickKind::Save {
                    suggested_name: suggested_file_name(name, "toml"),
                },
                filter_label: "TOML profile",
                extension: "toml",
            }),
            (ExchangeAction::ExportCommunity, Some(name)) => ExchangeEffect::PickFile(PickSpec {
                title: "Export community profile",
                kind: PickKind::Save {
                    suggested_name: suggested_file_name(name, "json"),
                },
                filter_label: "JSON",
                extension: "json",
            }),
            _ => return Vec::new(),
        };
        self.flow = Some(Flow {
            action,
            profile,
            path: None,
            fingerprint: None,
        });
        vec![effect]
    }

    fn picked(&mut self, path: P, mode: SaveMode) -> Vec<ExchangeEffect<P>> {
        let Some(flow) = self.flow.as_mut().filter(|flow| flow.path.is_none()) else {
            return Vec::new();
        };
        flow.path = Some(path.clone());
        let effect = match (flow.action, flow.profile.clone()) {
            (ExchangeAction::ImportLegacy, _) => ExchangeEffect::PreviewLegacy(path),
            (ExchangeAction::ExportToml, Some(profile)) => ExchangeEffect::ExportToml {
                profile,
                path,
                mode,
            },
            (ExchangeAction::ExportCommunity, Some(profile)) => ExchangeEffect::ExportCommunity {
                profile,
                path,
                mode,
            },
            _ => {
                self.flow = None;
                return Vec::new();
            }
        };
        vec![effect]
    }

    fn finish(&mut self, notice: ExchangeNotice<P>) -> Vec<ExchangeEffect<P>> {
        self.flow = None;
        vec![ExchangeEffect::Notify(notice)]
    }

    fn failed(&mut self, error: ServiceError) -> Vec<ExchangeEffect<P>> {
        let Some(action) = self.busy() else {
            return Vec::new();
        };
        self.finish(ExchangeNotice::Failed {
            action,
            message: error.message,
        })
    }

    fn previewed(&mut self, review: Result<LegacyReview, ServiceError>) -> Vec<ExchangeEffect<P>> {
        if self.busy() != Some(ExchangeAction::ImportLegacy) {
            return Vec::new();
        }
        match review {
            Err(error) => self.failed(error),
            Ok(review) if review.name_taken => {
                self.finish(ExchangeNotice::NameTaken { name: review.name })
            }
            Ok(review) => {
                if let Some(flow) = self.flow.as_mut() {
                    flow.fingerprint = Some(review.fingerprint);
                }
                vec![ExchangeEffect::ReviewLegacy(review)]
            }
        }
    }

    fn reviewed(&mut self, confirmed: bool) -> Vec<ExchangeEffect<P>> {
        let (path, fingerprint) = match &self.flow {
            Some(Flow {
                action: ExchangeAction::ImportLegacy,
                path: Some(path),
                fingerprint: Some(fingerprint),
                ..
            }) => (path.clone(), *fingerprint),
            _ => return Vec::new(),
        };
        if confirmed {
            vec![ExchangeEffect::ImportLegacy { path, fingerprint }]
        } else {
            self.flow = None;
            Vec::new()
        }
    }

    fn finished(&mut self, result: Result<Option<String>, ServiceError>) -> Vec<ExchangeEffect<P>> {
        let Some(flow) = self.flow.clone() else {
            return Vec::new();
        };
        let output = match result {
            Ok(output) => output,
            Err(error) => return self.failed(error),
        };
        let notice = match flow.action {
            ExchangeAction::MarkKnownGood => ExchangeNotice::MarkedKnownGood {
                profile: flow.profile.unwrap_or_default(),
            },
            ExchangeAction::ImportLegacy => ExchangeNotice::Imported {
                name: output.unwrap_or_default(),
            },
            action => {
                let Some(path) = flow.path else {
                    return Vec::new();
                };
                ExchangeNotice::Exported { action, path }
            }
        };
        self.finish(notice)
    }
}

impl<P: Clone> ViewModel for ProfileExchange<P> {
    type Intent = ExchangeIntent<P>;
    type Effect = ExchangeEffect<P>;

    fn reduce(&mut self, intent: ExchangeIntent<P>) -> Vec<ExchangeEffect<P>> {
        match intent {
            ExchangeIntent::Start { action, profile } => self.start(action, profile),
            ExchangeIntent::Picked(path, mode) => self.picked(path, mode),
            ExchangeIntent::PickCancelled => {
                // Only a flow waiting on its file dialog.
                let picking = self.flow.as_ref().is_some_and(|flow| {
                    flow.path.is_none() && flow.action != ExchangeAction::MarkKnownGood
                });
                if picking {
                    self.flow = None;
                }
                Vec::new()
            }
            ExchangeIntent::LegacyPreviewed(review) => self.previewed(review),
            ExchangeIntent::LegacyReviewed(confirmed) => self.reviewed(confirmed),
            ExchangeIntent::Finished(result) => self.finished(result),
        }
    }
}

/// Classic's suggested export file name: the profile name lowercased, runs of
/// anything but `a-z0-9` turned into `-`, trimmed of `-`, plus `.{extension}`
/// (`community-profile` when nothing is left).
pub fn suggested_file_name(profile: &str, extension: &str) -> String {
    let mut base = String::new();
    for c in profile.trim().chars().flat_map(char::to_lowercase) {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            base.push(c);
        } else if !base.ends_with('-') {
            base.push('-');
        }
    }
    let base = base.trim_matches('-');
    let base = if base.is_empty() {
        "community-profile"
    } else {
        base
    };
    format!("{base}.{extension}")
}

#[cfg(test)]
mod tests;
