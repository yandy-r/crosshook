//! Diagnostic Export (Classic `DiagnosticExportSection`): pick the archive
//! file in the save dialog, export the bundle off the UI thread, then offer
//! Open folder and Copy path.
//!
//! State is runtime-only; the bundle is a user-chosen file, not app state.

use std::path::PathBuf;

use crate::error::{ServiceError, ServiceErrorKind};
use crate::ViewModel;

/// File name proposed in the save dialog.
pub const SUGGESTED_FILE_NAME: &str = "crosshook-diagnostics.tar.gz";

/// A finished export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportDone {
    /// The archive's absolute path (Open folder, Copy path).
    pub path: PathBuf,
    /// The path with the home directory redacted, for display.
    pub display: String,
    /// What the bundle holds, e.g. "4 profiles, 12 logs, 3 Proton installs".
    pub summary: String,
}

/// User actions and service answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiagnosticsIntent {
    /// Flips "Redact home directory paths".
    ToggleRedact,
    /// Starts an export: asks for the destination first.
    Export,
    /// The save dialog answered: the file and whether replacing it was
    /// authorized, or `None` when cancelled.
    DestinationChosen(Option<(PathBuf, bool)>),
    /// The export ended.
    Exported(Result<ExportDone, ServiceError>),
    /// Shows the archive's folder.
    OpenFolder,
    /// Copies the archive's path.
    CopyPath,
}

/// Work the screen or the service does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiagnosticsEffect {
    /// Opens the portal save dialog (typed-path fallback when missing).
    ChooseDestination {
        /// Proposed file name.
        suggested_name: &'static str,
    },
    /// Writes the bundle to `path`.
    Export {
        /// Destination archive file.
        path: PathBuf,
        /// Replacing an existing file was authorized.
        replace: bool,
        /// Redact home paths.
        redact_paths: bool,
    },
    /// Opens the folder holding `path` (OpenURI portal).
    OpenFolder(PathBuf),
    /// Puts `path` on the clipboard.
    CopyPath(PathBuf),
}

/// Where the export stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExportPhase {
    /// Nothing runs.
    #[default]
    Idle,
    /// The save dialog is open.
    Choosing,
    /// The bundle is being written.
    Exporting,
}

/// The Diagnostic Export section's state.
#[derive(Debug, Clone)]
pub struct DiagnosticsModel {
    redact_paths: bool,
    phase: ExportPhase,
    done: Option<ExportDone>,
    error: Option<String>,
}

impl Default for DiagnosticsModel {
    fn default() -> Self {
        Self {
            redact_paths: true,
            phase: ExportPhase::Idle,
            done: None,
            error: None,
        }
    }
}

impl DiagnosticsModel {
    /// Redaction on (Classic's default), nothing exported.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether home paths are redacted.
    pub fn redact_paths(&self) -> bool {
        self.redact_paths
    }

    /// The export phase.
    pub fn phase(&self) -> ExportPhase {
        self.phase
    }

    /// The last finished export.
    pub fn done(&self) -> Option<&ExportDone> {
        self.done.as_ref()
    }

    /// The last export error (sanitized by the service).
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

impl ViewModel for DiagnosticsModel {
    type Intent = DiagnosticsIntent;
    type Effect = DiagnosticsEffect;

    fn reduce(&mut self, intent: DiagnosticsIntent) -> Vec<DiagnosticsEffect> {
        match intent {
            DiagnosticsIntent::ToggleRedact => {
                if self.phase == ExportPhase::Idle {
                    self.redact_paths = !self.redact_paths;
                }
                Vec::new()
            }
            DiagnosticsIntent::Export => {
                if self.phase != ExportPhase::Idle {
                    return Vec::new();
                }
                self.phase = ExportPhase::Choosing;
                vec![DiagnosticsEffect::ChooseDestination {
                    suggested_name: SUGGESTED_FILE_NAME,
                }]
            }
            DiagnosticsIntent::DestinationChosen(choice) => {
                if self.phase != ExportPhase::Choosing {
                    return Vec::new();
                }
                let Some((path, replace)) = choice else {
                    self.phase = ExportPhase::Idle;
                    return Vec::new();
                };
                self.phase = ExportPhase::Exporting;
                self.error = None;
                self.done = None;
                vec![DiagnosticsEffect::Export {
                    path,
                    replace,
                    redact_paths: self.redact_paths,
                }]
            }
            DiagnosticsIntent::Exported(result) => {
                if self.phase != ExportPhase::Exporting {
                    return Vec::new();
                }
                self.phase = ExportPhase::Idle;
                match result {
                    Ok(done) => self.done = Some(done),
                    Err(error) if error.kind == ServiceErrorKind::Cancelled => {}
                    Err(error) => self.error = Some(error.message),
                }
                Vec::new()
            }
            DiagnosticsIntent::OpenFolder => self
                .done
                .as_ref()
                .map(|done| DiagnosticsEffect::OpenFolder(done.path.clone()))
                .into_iter()
                .collect(),
            DiagnosticsIntent::CopyPath => self
                .done
                .as_ref()
                .map(|done| DiagnosticsEffect::CopyPath(done.path.clone()))
                .into_iter()
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Script;

    fn done() -> ExportDone {
        ExportDone {
            path: "/home/u/out/b.tar.gz".into(),
            display: "~/out/b.tar.gz".into(),
            summary: "1 profile".into(),
        }
    }

    #[test]
    fn export_asks_for_a_file_then_writes_it_with_the_redaction_choice() {
        let _ = Script::new(DiagnosticsModel::new())
            .step(DiagnosticsIntent::ToggleRedact, [])
            .assert_state(|vm| assert!(!vm.redact_paths()))
            .step(
                DiagnosticsIntent::Export,
                [DiagnosticsEffect::ChooseDestination {
                    suggested_name: SUGGESTED_FILE_NAME,
                }],
            )
            .step(DiagnosticsIntent::Export, [])
            // Redaction is frozen while an export is in flight.
            .step(DiagnosticsIntent::ToggleRedact, [])
            .step(
                DiagnosticsIntent::DestinationChosen(Some(("/out/b.tar.gz".into(), true))),
                [DiagnosticsEffect::Export {
                    path: "/out/b.tar.gz".into(),
                    replace: true,
                    redact_paths: false,
                }],
            )
            .assert_state(|vm| assert_eq!(vm.phase(), ExportPhase::Exporting))
            .step(DiagnosticsIntent::Exported(Ok(done())), [])
            .assert_state(|vm| {
                assert_eq!(vm.phase(), ExportPhase::Idle);
                assert_eq!(vm.done(), Some(&done()));
            })
            .step(
                DiagnosticsIntent::OpenFolder,
                [DiagnosticsEffect::OpenFolder(done().path)],
            )
            .step(
                DiagnosticsIntent::CopyPath,
                [DiagnosticsEffect::CopyPath(done().path)],
            );
    }

    #[test]
    fn a_cancelled_dialog_returns_to_idle_and_nothing_is_written() {
        let _ = Script::new(DiagnosticsModel::new())
            .step(
                DiagnosticsIntent::Export,
                [DiagnosticsEffect::ChooseDestination {
                    suggested_name: SUGGESTED_FILE_NAME,
                }],
            )
            .step(DiagnosticsIntent::DestinationChosen(None), [])
            .assert_state(|vm| assert_eq!(vm.phase(), ExportPhase::Idle))
            .step(DiagnosticsIntent::OpenFolder, [])
            .step(DiagnosticsIntent::CopyPath, []);
    }

    #[test]
    fn a_failed_export_shows_the_error_and_keeps_no_result() {
        let _ = Script::new(DiagnosticsModel::new())
            .step(
                DiagnosticsIntent::Export,
                [DiagnosticsEffect::ChooseDestination {
                    suggested_name: SUGGESTED_FILE_NAME,
                }],
            )
            .step(
                DiagnosticsIntent::DestinationChosen(Some(("/out/b.tar.gz".into(), false))),
                [DiagnosticsEffect::Export {
                    path: "/out/b.tar.gz".into(),
                    replace: false,
                    redact_paths: true,
                }],
            )
            .step(
                DiagnosticsIntent::Exported(Err(ServiceError::new(
                    ServiceErrorKind::Conflict,
                    "a file already exists there",
                ))),
                [],
            )
            .assert_state(|vm| {
                assert_eq!(vm.error(), Some("a file already exists there"));
                assert!(vm.done().is_none());
            })
            // A stale answer is ignored.
            .step(DiagnosticsIntent::Exported(Ok(done())), [])
            .assert_state(|vm| assert!(vm.done().is_none()));
    }
}
