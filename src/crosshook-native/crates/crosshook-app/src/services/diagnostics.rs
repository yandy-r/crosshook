//! Diagnostics service: user-requested `.tar.gz` diagnostic bundle export.

use std::path::PathBuf;

use crosshook_core::export::{
    build_diagnostic_bundle, export_diagnostic_bundle, is_valid_bundle_file_name,
    DiagnosticBundleFile, DiagnosticBundleOptions, DiagnosticBundleSummary,
};
use crosshook_core::metadata::{MetadataStatus, MetadataStore};
use crosshook_core::profile::ProfileStore;
use crosshook_core::settings::{RecentFilesStore, SettingsStore};

use super::export_target::{check_export_target, protected_roots, write_export};
use super::run_blocking;
use crate::crash_log::CrashLogDir;
use crate::presenter::{sanitize_display_path_with_home, sanitize_message};
use crate::AppError;

/// Extra file a frontend contributes to the bundle (the native UI's recent
/// log lines and renderer info). Archived under the bundle's `app/`
/// subdirectory, next to the crash logs the service adds itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagnosticAttachment {
    /// Single relative file name: non-empty, not `.`/`..`, and free of `/`,
    /// `\`, and NUL.
    pub name: String,
    /// Raw contents. UTF-8 contents are home-path redacted when
    /// [`DiagnosticsRequest::redact_paths`] is set; binary data is kept as is.
    pub contents: Vec<u8>,
}

/// Diagnostic export parameters.
#[derive(Debug, Clone, Default)]
pub struct DiagnosticsRequest {
    /// Redact the home directory from collected text.
    pub redact_paths: bool,
    /// Output directory; defaults to the system temp directory.
    pub output_dir: Option<PathBuf>,
    /// Extra files to include under `app/`.
    pub attachments: Vec<DiagnosticAttachment>,
    /// User-chosen archive file (the save dialog's pick). When set, the
    /// bundle is published there atomically and `output_dir` is ignored.
    pub output_file: Option<ExportFile>,
}

/// A `.tar.gz` destination picked in a save dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportFile {
    /// Absolute path of the archive file.
    pub path: PathBuf,
    /// Whether the chooser authorized replacing an existing file.
    pub replace: bool,
}

/// Result of a successful export.
#[derive(Debug, Clone)]
pub struct DiagnosticsExport {
    /// Absolute archive path.
    pub archive_path: PathBuf,
    /// Archive path with the home directory redacted, for display.
    pub display_path: String,
    /// Summary of collected content.
    pub summary: DiagnosticBundleSummary,
}

/// Diagnostics service. Cheap to clone.
#[derive(Clone)]
pub struct DiagnosticsService {
    profile_store: ProfileStore,
    settings_store: SettingsStore,
    recent_files_store: RecentFilesStore,
    metadata_store: MetadataStore,
    /// Crash logs added to every export as `app/crash-*.log`; `None` when
    /// the log directory cannot be resolved.
    crash_logs: Option<CrashLogDir>,
    /// Home directory redacted from [`DiagnosticsExport::display_path`];
    /// read from `HOME` at construction.
    display_home: Option<PathBuf>,
}

impl DiagnosticsService {
    /// Creates a service over the given stores.
    pub fn new(
        profile_store: ProfileStore,
        settings_store: SettingsStore,
        recent_files_store: RecentFilesStore,
        metadata_store: MetadataStore,
    ) -> Self {
        Self {
            profile_store,
            settings_store,
            recent_files_store,
            metadata_store,
            crash_logs: CrashLogDir::resolve(),
            display_home: std::env::var_os("HOME").map(PathBuf::from),
        }
    }

    /// Overrides the crash log directory (tests).
    #[cfg(test)]
    pub(crate) fn with_crash_log_dir(mut self, dir: CrashLogDir) -> Self {
        self.crash_logs = Some(dir);
        self
    }

    /// Overrides the home directory redacted from display paths (tests).
    #[cfg(test)]
    pub(crate) fn with_display_home(mut self, home: PathBuf) -> Self {
        self.display_home = Some(home);
        self
    }

    /// Metadata store health for the UI degraded-state banner. Queries SQLite
    /// `PRAGMA user_version` on Tokio's blocking pool so the caller's async
    /// worker never blocks on the connection mutex; the JSON shape is part of
    /// the IPC contract: `{"state":"ok"}`,
    /// `{"state":"newer_schema","found":N,"supported":N}`,
    /// `{"state":"disabled","reason":"..."}`.
    ///
    /// # Errors
    /// Blocking-task panic or cancellation mapped to a sanitized [`AppError`].
    pub async fn metadata_status(&self) -> Result<MetadataStatus, AppError> {
        let metadata = self.metadata_store.clone();
        run_blocking(move || Ok(metadata.status())).await
    }

    /// Writes a diagnostic bundle: the core sections, the kept crash logs
    /// (`app/crash-*.log`, none when there are no crashes, as in Classic) and
    /// the request's attachments. Invalid attachment names fail with a
    /// validation error before anything is written.
    pub async fn export(&self, request: DiagnosticsRequest) -> Result<DiagnosticsExport, AppError> {
        if request
            .attachments
            .iter()
            .any(|attachment| !is_valid_bundle_file_name(&attachment.name))
        {
            return Err(AppError::validation(
                "attachments",
                "attachment name must be a single relative file name",
            ));
        }
        let service = self.clone();
        run_blocking(move || {
            let redact = request.redact_paths;
            let crash_logs = service
                .crash_logs
                .as_ref()
                .map(CrashLogDir::read_all)
                .unwrap_or_default();
            let extra_files = crash_logs
                .into_iter()
                .chain(
                    request
                        .attachments
                        .into_iter()
                        .map(|attachment| (attachment.name, attachment.contents)),
                )
                .map(|(name, contents)| DiagnosticBundleFile {
                    name,
                    contents: if redact {
                        redact_contents(contents)
                    } else {
                        contents
                    },
                })
                .collect();
            let options = DiagnosticBundleOptions {
                redact_paths: redact,
                output_dir: request.output_dir,
                metadata_status: Some(service.metadata_store.status()),
                metadata_backup_files: service.metadata_store.backup_files(),
                extra_files,
                recent_files_path: Some(service.recent_files_store.path.clone()),
            };
            let (archive_path, summary) = match request.output_file {
                Some(file) => service.publish_to_file(&file, &options)?,
                None => {
                    let result = export_diagnostic_bundle(
                        &service.profile_store,
                        &service.settings_store,
                        &options,
                    )?;
                    (PathBuf::from(result.archive_path), result.summary)
                }
            };
            Ok(DiagnosticsExport {
                display_path: sanitize_display_path_with_home(
                    &archive_path,
                    service.display_home.as_deref(),
                ),
                archive_path,
                summary,
            })
        })
        .await
    }

    /// Builds the bundle in memory and publishes it to `file` atomically
    /// (same-directory temporary file; no replacement unless the chooser
    /// authorized it). The target is checked first: absolute, `.gz`, a
    /// regular file or absent, and outside CrossHook's own folders.
    fn publish_to_file(
        &self,
        file: &ExportFile,
        options: &DiagnosticBundleOptions,
    ) -> Result<(PathBuf, DiagnosticBundleSummary), AppError> {
        let roots = protected_roots(&[
            &self.profile_store.base_path,
            &self.settings_store.base_path,
        ]);
        // Fail fast before the (slow) build, then check again right before
        // publishing so a folder swapped meanwhile is still refused.
        check_export_target(&roots, &file.path, "gz")?;
        let (bytes, summary) =
            build_diagnostic_bundle(&self.profile_store, &self.settings_store, options)?;
        let target = check_export_target(&roots, &file.path, "gz")?;
        write_export(&target, &bytes, file.replace)?;
        Ok((target, summary))
    }
}

/// Redacts home paths in UTF-8 `contents`; non-UTF-8 data is returned as is.
fn redact_contents(contents: Vec<u8>) -> Vec<u8> {
    match String::from_utf8(contents) {
        Ok(text) => sanitize_message(&text).into_bytes(),
        Err(error) => error.into_bytes(),
    }
}

#[cfg(test)]
mod tests;
