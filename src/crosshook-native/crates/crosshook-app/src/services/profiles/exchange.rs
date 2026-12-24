//! Legacy `.profile` import and TOML file export for user-chosen files.
//!
//! Both read or write a path the user picked outside CrossHook's stores, so
//! every check runs here, behind the UI: the legacy file is opened once with
//! `O_NOFOLLOW` (no symlink), must be a regular `.profile` file of at most
//! [`MAX_LEGACY_PROFILE_BYTES`] with a well-formed Steam App ID, and is
//! parsed from that one handle; the import itself runs through the commit
//! pipeline (`Imported`, observe → `Import` revision → health invalidation)
//! and never overwrites a profile.
//! A TOML export is the exact text `export_toml` returns (Classic
//! `profile_export_toml`, hooks stripped), written atomically to a `.toml`
//! path that `export_target` accepts (outside every CrossHook folder), so an
//! export can never plant a profile or replace settings behind the writer.
//! The import refuses a file that changed between the review and the
//! import. Error messages carry no paths.

use std::fs::{File, OpenOptions};
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::PathBuf;

use crosshook_core::metadata::{ConfigRevisionSource, SyncSource};
use crosshook_core::profile::{parse_legacy, GameProfile, ProfileStore};
use crosshook_core::steam::validate_steam_app_id;
use nix::libc;
use serde::Serialize;

use super::lifecycle::{create_effects, shareable_toml};
use super::run_blocking;
use super::types::{Persisted, ProfileCommit, ProfileMutation};
use super::writer::CommitContext;
use super::ProfileWriter;
use crate::services::export_target::{
    check_exchange_export_target, io_error, protected_roots, write_export,
};
use crate::services::ExchangeFile;
use crate::{AppError, AppErrorKind, ProfileChangeReason};

/// Largest legacy `.profile` file accepted, in bytes. Real files are a few
/// hundred bytes of `Key=Value` lines.
pub const MAX_LEGACY_PROFILE_BYTES: u64 = 64 * 1024;

/// A legacy file imported as a new profile.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LegacyImport {
    /// The new profile's name.
    pub name: String,
    /// The profile written (unknown keys cleared).
    pub profile: GameProfile,
}

/// What importing a legacy file would create. Nothing is written.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LegacyImportPreview {
    /// The profile name (the trimmed file stem).
    pub name: String,
    /// The converted profile.
    pub profile: GameProfile,
    /// A profile of that name already exists; importing would fail.
    pub name_taken: bool,
    /// Identifies the bytes previewed; [`ProfileWriter::import_legacy`]
    /// refuses a file that changed since (valid within this process).
    pub fingerprint: u64,
}

impl ProfileWriter {
    /// Reads and converts the legacy `.profile` at `path` without writing.
    ///
    /// # Errors
    /// `Validation` (field `path`) for a symlink, a non-regular file, another
    /// extension, a file over [`MAX_LEGACY_PROFILE_BYTES`], non-UTF-8 text or
    /// a file stem that is not a valid profile name; `Validation` (field
    /// `steam.app_id`) for a malformed Steam App ID; `NotFound` / `Io` when it
    /// cannot be read.
    pub async fn preview_legacy(
        &self,
        path: impl Into<ExchangeFile>,
    ) -> Result<LegacyImportPreview, AppError> {
        let profiles = self.profiles.clone();
        let path = path.into();
        run_blocking(move || {
            let file = read_legacy_file(&path)?;
            let mut profile = GameProfile::from(parse_legacy(&file.content));
            profile.clear_extra();
            Ok(LegacyImportPreview {
                name_taken: profiles.profile_exists(&file.name),
                fingerprint: fingerprint(&file.content),
                name: file.name,
                profile,
            })
        })
        .await
    }

    /// Imports the legacy `.profile` at `path`, as reviewed (`fingerprint`
    /// from [`Self::preview_legacy`]), as a TOML profile named after its
    /// trimmed file stem. Publishes `Imported`; records an `Import` revision.
    /// Never overwrites a profile.
    ///
    /// # Errors
    /// The [`Self::preview_legacy`] errors (before any side effect),
    /// `Conflict` when the file changed since the preview or a profile of
    /// that name exists (left untouched), or a filesystem failure.
    pub async fn import_legacy(
        &self,
        path: impl Into<ExchangeFile>,
        fingerprint: u64,
    ) -> Result<ProfileCommit<LegacyImport>, AppError> {
        let path = path.into();
        let file = run_blocking(move || read_legacy_file(&path)).await?;
        if self::fingerprint(&file.content) != fingerprint {
            return Err(AppError::new(
                AppErrorKind::Conflict,
                "the legacy file changed after the review; choose it again",
            ));
        }
        self.commit(
            ImportLegacyProfile {
                name: file.name,
                content: file.content,
            },
            ProfileChangeReason::Imported,
        )
        .await
    }

    /// Writes the saved profile `name` as shareable TOML (Classic
    /// `profile_export_toml` with hooks stripped, byte for byte) to `output`.
    /// An existing file requires `replace_existing`. Returns the host path. Records nothing.
    ///
    /// # Errors
    /// `Validation` for an invalid name or a target `export_target` refuses
    /// (relative, not `.toml`, not a regular file, inside a CrossHook
    /// folder); `NotFound` for a missing profile or folder; `Io` on write
    /// failure; `Conflict` if replacement was not authorized.
    pub async fn export_toml_file(
        &self,
        name: String,
        output: impl Into<ExchangeFile>,
        replace_existing: bool,
    ) -> Result<PathBuf, AppError> {
        let name = ProfileStore::validate_profile_name(&name)?;
        let output = output.into();
        let profiles = self.profiles.clone();
        let roots = protected_roots(&[&self.profiles.base_path, &self.settings.base_path]);
        run_blocking(move || {
            let target = check_exchange_export_target(&roots, &output, "toml")?;
            let profile = profiles.load(&name)?;
            let text = shareable_toml(&name, &profile, false)?;
            write_export(&target, text.as_bytes(), replace_existing)?;
            Ok(output.host_path)
        })
        .await
    }
}

struct LegacyFile {
    name: String,
    content: String,
}

fn invalid(message: &'static str) -> AppError {
    AppError::validation("path", message)
}

/// Opens `path` once (no symlink, no blocking on a FIFO), checks it is a
/// small regular `.profile` file, reads it from that handle, and checks its
/// Steam App ID.
fn read_legacy_file(selection: &ExchangeFile) -> Result<LegacyFile, AppError> {
    let path = &selection.host_path;
    let access = selection.access_path();
    if !path.is_absolute() || !access.is_absolute() {
        return Err(invalid("the legacy profile path must be absolute"));
    }
    if access.file_name() != path.file_name() {
        return Err(invalid(
            "the document portal returned an invalid legacy profile path",
        ));
    }
    let has_extension = path
        .extension()
        .and_then(|value| value.to_str())
        .is_some_and(|value| value.eq_ignore_ascii_case("profile"));
    if !has_extension {
        return Err(invalid("choose a legacy .profile file"));
    }
    let stem = path
        .file_stem()
        .and_then(|value| value.to_str())
        .ok_or_else(|| invalid("the legacy file name is not a valid profile name"))?;
    let name = ProfileStore::validate_profile_name(stem)
        .map_err(|_| invalid("the legacy file name is not a valid profile name"))?;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(access)
        .map_err(|error| match error.raw_os_error() {
            Some(libc::ELOOP) => invalid("the legacy profile must not be a symbolic link"),
            _ => io_error(&error, "read"),
        })?;
    let content = read_small_regular(file)?;
    check_steam_app_id(&content)?;
    Ok(LegacyFile { name, content })
}

/// Applies the save path's Steam App ID rule to the ID the import would store
/// as `steam.app_id`.
fn check_steam_app_id(content: &str) -> Result<(), AppError> {
    validate_steam_app_id(&parse_legacy(content).steam_app_id).map_err(|error| {
        AppError::validation(
            "steam.app_id",
            format!("Invalid Steam App ID in the legacy profile: {error}"),
        )
    })
}

fn read_small_regular(file: File) -> Result<String, AppError> {
    let meta = file.metadata().map_err(|error| io_error(&error, "read"))?;
    if !meta.file_type().is_file() {
        return Err(invalid("the legacy profile must be a regular file"));
    }
    if meta.len() > MAX_LEGACY_PROFILE_BYTES {
        return Err(invalid("the legacy profile file is too large"));
    }
    let mut bytes = Vec::new();
    file.take(MAX_LEGACY_PROFILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| io_error(&error, "read"))?;
    if bytes.len() as u64 > MAX_LEGACY_PROFILE_BYTES {
        return Err(invalid("the legacy profile file is too large"));
    }
    String::from_utf8(bytes).map_err(|_| invalid("the legacy profile is not a text file"))
}

pub(super) fn fingerprint(content: &str) -> u64 {
    use std::hash::{Hash as _, Hasher as _};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    content.hash(&mut hasher);
    hasher.finish()
}

/// The legacy import under the writer lock: the name and text were read and
/// validated before the commit.
struct ImportLegacyProfile {
    name: String,
    content: String,
}

impl ProfileMutation for ImportLegacyProfile {
    type Output = LegacyImport;

    fn accepts(&self, reason: &ProfileChangeReason) -> bool {
        matches!(reason, ProfileChangeReason::Imported)
    }

    fn persist(self, ctx: &CommitContext<'_>) -> Result<Persisted<LegacyImport>, AppError> {
        let Self { name, content } = self;
        let mut profile = ctx.profiles.import_legacy_content(&name, &content)?;
        let effects = create_effects(
            &name,
            profile.clone(),
            SyncSource::ExchangeImport,
            None,
            ConfigRevisionSource::Import,
        );
        profile.clear_extra();
        Ok(Persisted {
            output: LegacyImport {
                name: name.clone(),
                profile,
            },
            effects,
            names: Some(vec![name]),
        })
    }
}
