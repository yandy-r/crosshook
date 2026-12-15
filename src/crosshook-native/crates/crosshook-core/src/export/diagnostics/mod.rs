//! Diagnostic bundle export — collects system info, profiles, logs, and Steam
//! diagnostics into a single `.tar.gz` archive for bug reports.

mod crosshook_info;
mod health;
mod launch_logs;
mod logs;
mod metadata_status;
mod profiles;
mod secrets;
mod steam_diagnostics;
mod system_info;
mod url_credentials;

mod gamepads;
pub use gamepads::{gamepads_json, GamepadClass, GamepadDiagnostic};

use std::borrow::Cow;
use std::env;
use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use chrono::Utc;
use flate2::write::GzEncoder;
use flate2::Compression;
use memchr::memmem;
use serde::{Deserialize, Serialize};
use tar::Builder;

use crate::fs_util::redact_home;
use crate::metadata::MetadataStatus;
use crate::profile::ProfileStore;
use crate::runtime_files::{self, PrivateDir, RuntimeDirError};
use crate::settings::SettingsStore;

use self::crosshook_info::collect_crosshook_info;
use self::health::collect_health_summary;
use self::launch_logs::collect_launch_logs;
use self::logs::collect_app_logs;
use self::metadata_status::collect_metadata_status;
use self::profiles::{collect_profiles, collect_settings};
use self::secrets::{settings_secrets, SecretScrubber};
use self::steam_diagnostics::collect_steam_diagnostics;
use self::system_info::collect_system_info;

/// Options controlling diagnostic bundle generation.
#[derive(Debug, Clone, Default)]
pub struct DiagnosticBundleOptions {
    /// When `true`, replaces the user's home directory with `~` in every entry
    /// (profiles, settings, logs, Steam diagnostics, the health summary and the
    /// extra files).
    pub redact_paths: bool,
    /// Override the output directory. Without one the bundle is created as a
    /// new `0600` file with a random name suffix in the private per-user
    /// directory of [`runtime_files::diagnostics_dir`].
    pub output_dir: Option<PathBuf>,
    /// Metadata store health. When `Some`, the bundle includes
    /// `metadata-status.json`.
    pub metadata_status: Option<MetadataStatus>,
    /// Owned metadata backup files to list in `metadata-status.json`.
    pub metadata_backup_files: Vec<PathBuf>,
    /// Caller-supplied files written under the bundle's
    /// [`DIAGNOSTIC_BUNDLE_EXTRA_FILES_DIR`] subdirectory. Each name must pass
    /// [`is_valid_bundle_file_name`]; contents are archived verbatim apart
    /// from secret scrubbing and, with `redact_paths`, home-path redaction.
    pub extra_files: Vec<DiagnosticBundleFile>,
    /// Recent-files TOML path. When `Some`, that file is never exported as a
    /// profile if it sits in the profiles directory, like the settings file.
    pub recent_files_path: Option<PathBuf>,
}

/// Bundle subdirectory holding [`DiagnosticBundleOptions::extra_files`].
pub const DIAGNOSTIC_BUNDLE_EXTRA_FILES_DIR: &str = "app";

/// A caller-supplied file to include in the diagnostic bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagnosticBundleFile {
    /// Single relative file name (no separators, `..`, or NUL).
    pub name: String,
    /// Raw file contents.
    pub contents: Vec<u8>,
}

/// Returns `true` when `name` is a single relative file name that is safe to
/// place under [`DIAGNOSTIC_BUNDLE_EXTRA_FILES_DIR`]: non-empty, not `.` or
/// `..`, and free of `/`, `\`, and NUL.
pub fn is_valid_bundle_file_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\', '\0'])
}

/// Result returned after successful bundle creation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticBundleResult {
    /// Absolute path to the generated `.tar.gz` archive.
    pub archive_path: String,
    /// Human-readable summary of what was collected.
    pub summary: DiagnosticBundleSummary,
}

/// Summary of bundle contents for display in the UI or CLI.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticBundleSummary {
    pub crosshook_version: String,
    pub profile_count: usize,
    pub log_file_count: usize,
    pub proton_install_count: usize,
    pub generated_at: String,
}

/// Errors that can occur during bundle generation.
#[derive(Debug)]
pub enum DiagnosticBundleError {
    Io {
        action: &'static str,
        path: PathBuf,
        source: io::Error,
    },
    Archive(String),
    /// The private default directory or the archive file in it could not be
    /// opened or created.
    PrivateDir(RuntimeDirError),
}

impl Display for DiagnosticBundleError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io {
                action,
                path,
                source,
            } => write!(f, "failed to {action} '{}': {source}", path.display()),
            Self::Archive(message) => write!(f, "archive error: {message}"),
            Self::PrivateDir(source) => {
                write!(
                    f,
                    "failed to create the archive in the private directory: {source}"
                )
            }
        }
    }
}

impl Error for DiagnosticBundleError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Archive(_) => None,
            Self::PrivateDir(source) => Some(source),
        }
    }
}

/// Assembles a diagnostic bundle archive containing system info, profiles,
/// logs, and Steam diagnostics.
pub fn export_diagnostic_bundle(
    profile_store: &ProfileStore,
    settings_store: &SettingsStore,
    options: &DiagnosticBundleOptions,
) -> Result<DiagnosticBundleResult, DiagnosticBundleError> {
    export_diagnostic_bundle_in(
        profile_store,
        settings_store,
        options,
        runtime_files::diagnostics_dir,
    )
}

/// [`export_diagnostic_bundle`] with the private default directory supplied
/// by `default_dir` (test seam). `default_dir` is only called without an
/// explicit `output_dir`.
fn export_diagnostic_bundle_in(
    profile_store: &ProfileStore,
    settings_store: &SettingsStore,
    options: &DiagnosticBundleOptions,
    default_dir: impl FnOnce() -> Result<PrivateDir, RuntimeDirError>,
) -> Result<DiagnosticBundleResult, DiagnosticBundleError> {
    check_extra_files(options)?;
    let prefix = bundle_prefix();
    let (archive_path, archive_file) = match &options.output_dir {
        Some(dir) => create_in_chosen_dir(dir, &prefix)?,
        None => create_in_private_dir(default_dir, &prefix)?,
    };

    let (_file, summary) = write_bundle(
        archive_file,
        &prefix,
        &archive_path,
        profile_store,
        settings_store,
        options,
    )?;
    Ok(DiagnosticBundleResult {
        archive_path: archive_path.to_string_lossy().into_owned(),
        summary,
    })
}

/// Creates `<prefix>.tar.gz` in the user-chosen `dir`, creating `dir` first.
fn create_in_chosen_dir(
    dir: &Path,
    prefix: &str,
) -> Result<(PathBuf, File), DiagnosticBundleError> {
    fs::create_dir_all(dir).map_err(|source| DiagnosticBundleError::Io {
        action: "create the output directory",
        path: dir.to_path_buf(),
        source,
    })?;
    let archive_path = dir.join(format!("{prefix}.tar.gz"));
    let archive_file = File::create(&archive_path).map_err(|source| DiagnosticBundleError::Io {
        action: "create the archive file",
        path: archive_path.clone(),
        source,
    })?;
    Ok((archive_path, archive_file))
}

/// Creates a new `0600` `<prefix>-<random>.tar.gz` in the private default
/// directory, exclusively and without following a symlink.
fn create_in_private_dir(
    default_dir: impl FnOnce() -> Result<PrivateDir, RuntimeDirError>,
    prefix: &str,
) -> Result<(PathBuf, File), DiagnosticBundleError> {
    let dir = default_dir().map_err(DiagnosticBundleError::PrivateDir)?;
    runtime_files::create_private_file_with_random_suffix(&dir, prefix, "tar.gz")
        .map_err(DiagnosticBundleError::PrivateDir)
}

/// Builds the same bundle as [`export_diagnostic_bundle`] in memory and
/// returns the `.tar.gz` bytes with the summary, for a caller that publishes
/// the archive itself (atomically, to a user-chosen file). `output_dir` is
/// ignored.
///
/// # Errors
/// An invalid extra file name or an archive failure.
pub fn build_diagnostic_bundle(
    profile_store: &ProfileStore,
    settings_store: &SettingsStore,
    options: &DiagnosticBundleOptions,
) -> Result<(Vec<u8>, DiagnosticBundleSummary), DiagnosticBundleError> {
    check_extra_files(options)?;
    let prefix = bundle_prefix();
    write_bundle(
        Vec::new(),
        &prefix,
        Path::new(&format!("{prefix}.tar.gz")),
        profile_store,
        settings_store,
        options,
    )
}

fn check_extra_files(options: &DiagnosticBundleOptions) -> Result<(), DiagnosticBundleError> {
    if options
        .extra_files
        .iter()
        .any(|file| !is_valid_bundle_file_name(&file.name))
    {
        return Err(DiagnosticBundleError::Archive(
            "invalid extra file name".to_string(),
        ));
    }
    Ok(())
}

/// `crosshook-diagnostics-<utc timestamp>`: the archive's top directory.
fn bundle_prefix() -> String {
    format!(
        "crosshook-diagnostics-{}",
        Utc::now().format("%Y%m%d-%H%M%S")
    )
}

/// Writes the bundle's gzip stream for `prefix` into `sink` and returns the
/// sink with the summary. `path` only labels a finalize error.
fn write_bundle<W: io::Write>(
    sink: W,
    prefix: &str,
    path: &Path,
    profile_store: &ProfileStore,
    settings_store: &SettingsStore,
    options: &DiagnosticBundleOptions,
) -> Result<(W, DiagnosticBundleSummary), DiagnosticBundleError> {
    // Read settings once so the scrubber and the bundled copy see the same contents.
    let settings_path = settings_store.settings_path();
    let settings_content = fs::read_to_string(&settings_path).ok();

    // Profiles are collected first: the scrubber needs their masked values
    // before any entry that could echo them (health summary, logs) is written.
    let excluded_profile_paths: Vec<PathBuf> = std::iter::once(settings_path)
        .chain(options.recent_files_path.clone())
        .collect();
    let profiles = collect_profiles(profile_store, &excluded_profile_paths, options.redact_paths);

    let scrubber = SecretScrubber::new(
        settings_secrets(settings_content.as_deref().unwrap_or(""))
            .into_iter()
            .chain(profiles.secrets.iter().cloned()),
    );
    let encoder = GzEncoder::new(sink, Compression::default());
    let mut bundle = BundleWriter {
        tar: Builder::new(encoder),
        prefix: prefix.to_owned(),
        scrubber,
        redact_home: options
            .redact_paths
            .then(|| env::var("HOME").unwrap_or_default()),
    };

    // -- Collect and add each section --

    let system_info = collect_system_info();
    bundle.append_text("system-info.txt", &system_info)?;

    let crosshook_info = collect_crosshook_info(settings_store, options.redact_paths);
    bundle.append_text("crosshook-info.txt", &crosshook_info)?;

    let health_summary = collect_health_summary(profile_store, &profiles, &bundle.scrubber);
    bundle.append_text("health-summary.json", &health_summary)?;

    if let Some(status) = &options.metadata_status {
        let metadata_text =
            collect_metadata_status(status, &options.metadata_backup_files, options.redact_paths);
        bundle.append_text("metadata-status.json", &metadata_text)?;
    }

    let (steam_diag_text, proton_installs_json, proton_install_count) = collect_steam_diagnostics();
    bundle.append_text("steam-diagnostics.txt", &steam_diag_text)?;
    bundle.append_text("proton-installs.json", &proton_installs_json)?;

    let settings_text = collect_settings(settings_content.as_deref(), options.redact_paths);
    bundle.append_text("settings.toml", &settings_text)?;

    for (name, content) in &profiles.entries {
        bundle.append_text(&format!("profiles/{name}.toml"), content)?;
    }

    let app_logs = collect_app_logs();
    for (filename, data) in &app_logs {
        bundle.append_bytes(&format!("logs/app/{filename}"), data)?;
    }

    let launch_logs = collect_launch_logs();
    for (entry_path, data) in &launch_logs {
        bundle.append_bytes(entry_path, data)?;
    }

    let log_file_count = app_logs.len() + launch_logs.len();

    for file in &options.extra_files {
        let entry_path = format!("{DIAGNOSTIC_BUNDLE_EXTRA_FILES_DIR}/{}", file.name);
        bundle.append_bytes(&entry_path, &file.contents)?;
    }

    // Finalize the archive.
    let encoder = bundle
        .tar
        .into_inner()
        .map_err(|error| DiagnosticBundleError::Archive(error.to_string()))?;
    let sink = encoder
        .finish()
        .map_err(|source| DiagnosticBundleError::Io {
            action: "finalize the gzip stream",
            path: path.to_path_buf(),
            source,
        })?;

    Ok((
        sink,
        DiagnosticBundleSummary {
            crosshook_version: env!("CARGO_PKG_VERSION").to_string(),
            profile_count: profiles.entries.len(),
            log_file_count,
            proton_install_count,
            generated_at: Utc::now().to_rfc3339(),
        },
    ))
}

fn redact_home_paths(text: &str) -> String {
    redact_home_paths_in(text, &env::var("HOME").unwrap_or_default())
}

/// Replaces `home`, and the Flatpak host view of it (`/run/host<home>`),
/// with `~` in `text`. An empty or root `home` redacts nothing.
fn redact_home_paths_in(text: &str, home: &str) -> String {
    let home = home.trim_end_matches('/');
    if home.is_empty() {
        return text.to_string();
    }
    // Under Flatpak the host's root is mounted at `/run/host`, so
    // `/run/host<HOME>` names the same directory. It goes first: the plain
    // pass would not match it (the `t` before `<HOME>` is not a boundary).
    let host_view = redact_home(text, &format!("{FLATPAK_HOST_ROOT}{home}"), "~");
    redact_home(&host_view, home, "~")
}

/// Where Flatpak mounts the host's root file system inside the sandbox.
const FLATPAK_HOST_ROOT: &str = "/run/host";

/// [`redact_home_paths_in`] over raw entry bytes: each valid UTF-8 run is
/// redacted and every invalid byte is kept as it is. Data that does not
/// contain `home` at all is returned unchanged without being copied.
fn redact_bytes_home_paths<'a>(data: &'a [u8], home: &str) -> Cow<'a, [u8]> {
    let trimmed = home.trim_end_matches('/');
    if trimmed.is_empty() || memmem::find(data, trimmed.as_bytes()).is_none() {
        return Cow::Borrowed(data);
    }
    let mut out = Vec::with_capacity(data.len());
    for chunk in data.utf8_chunks() {
        out.extend_from_slice(redact_home_paths_in(chunk.valid(), trimmed).as_bytes());
        out.extend_from_slice(chunk.invalid());
    }
    Cow::Owned(out)
}

/// Archive writer that scrubs configured secret values from every entry and,
/// when `redact_home` is set, then replaces that home directory with `~`.
/// Scrubbing runs first so a secret whose value is a home path still matches.
struct BundleWriter<W: io::Write> {
    tar: Builder<W>,
    prefix: String,
    scrubber: SecretScrubber,
    redact_home: Option<String>,
}

impl<W: io::Write> BundleWriter<W> {
    fn append_text(
        &mut self,
        entry_path: &str,
        content: &str,
    ) -> Result<(), DiagnosticBundleError> {
        self.append_bytes(entry_path, content.as_bytes())
    }

    fn append_bytes(&mut self, entry_path: &str, data: &[u8]) -> Result<(), DiagnosticBundleError> {
        let full_path = format!("{}/{entry_path}", self.prefix);
        let scrubbed = self.scrubber.scrub(data);
        let redacted = self.redact_home.as_deref().and_then(|home| {
            match redact_bytes_home_paths(&scrubbed, home) {
                Cow::Owned(redacted) => Some(redacted),
                Cow::Borrowed(_) => None,
            }
        });
        let data = redacted.map_or(scrubbed, Cow::Owned);

        let mut header = tar::Header::new_gnu();
        header.set_size(data.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();

        self.tar
            .append_data(&mut header, &full_path, data.as_ref())
            .map_err(|error| DiagnosticBundleError::Archive(error.to_string()))
    }
}

#[cfg(test)]
mod default_dir_tests;
#[cfg(test)]
mod leak_tests;
#[cfg(test)]
mod tests;
