use std::path::{Path, PathBuf};

use crosshook_core::metadata::sha256_hex;
use crosshook_core::profile::{
    community_profile_json, export_community_profile, preview_community_profile_contents,
    preview_community_profile_import, CommunityExportResult, CommunityImportPreview,
    CommunityImportResult, GameProfile,
};
use serde::Serialize;

use super::containment::{open_in_taps, read_tap_manifest, require_regular_json, TapManifest};
use super::taps::current_workspaces;
use super::CommunityService;
use crate::services::export_target::{check_exchange_export_target, protected_roots, write_export};
use crate::services::{profiles::ProfileCommit, run_blocking, ExchangeFile};
use crate::{AppError, AppErrorKind};

/// Read-only catalog preview for Classic. The revision identifies the source
/// bytes so a tap refresh cannot change what the user's import saves.
#[derive(Debug, Serialize)]
pub struct CatalogImportPreview {
    /// Proposed profile after the existing import hydration.
    pub profile: GameProfile,
    /// SHA-256 of the contained manifest bytes used for this preview.
    pub revision: String,
}

impl CommunityService {
    /// Exports a shareable profile to the user's selected destination.
    pub async fn export_profile(
        &self,
        profile_name: String,
        output_path: String,
    ) -> Result<CommunityExportResult, AppError> {
        let profiles = self.profiles.clone();
        run_blocking(move || {
            Ok(export_community_profile(
                &profiles.base_path,
                profile_name.trim(),
                &PathBuf::from(output_path),
            )?)
        })
        .await
    }

    /// Writes the community manifest of `profile_name` (the same JSON as
    /// [`Self::export_profile`]) to the user-chosen `output`, atomically,
    /// after the `export_target` checks: absolute `.json` path, regular file
    /// if it exists, outside every CrossHook folder. No folder is created.
    /// An existing file requires `replace_existing`. Returns the host path.
    ///
    /// # Errors
    /// `Validation` for a refused target; `NotFound` for a missing profile
    /// or folder; `Io` on read or write failure; `Conflict` if replacement
    /// was not authorized. Messages carry no paths.
    pub async fn export_profile_file(
        &self,
        profile_name: String,
        output: impl Into<ExchangeFile>,
        replace_existing: bool,
    ) -> Result<PathBuf, AppError> {
        let name = crosshook_core::profile::ProfileStore::validate_profile_name(&profile_name)?;
        let output = output.into();
        let profiles_dir = self.profiles.base_path.clone();
        let roots = protected_roots(&[&self.profiles.base_path, &self.settings.base_path]);
        run_blocking(move || {
            let target = check_exchange_export_target(&roots, &output, "json")?;
            let json = community_profile_json(&profiles_dir, &name)?;
            write_export(&target, json.as_bytes(), replace_existing)?;
            Ok(output.host_path)
        })
        .await
    }

    /// Previews any user-selected local JSON file, reading its canonical path.
    pub async fn prepare_import(&self, path: PathBuf) -> Result<CommunityImportPreview, AppError> {
        let settings = self.settings.clone();
        let taps = self.taps.clone();
        run_blocking(move || {
            let canonical = path.canonicalize().map_err(|error| {
                AppError::new(
                    if error.kind() == std::io::ErrorKind::NotFound {
                        AppErrorKind::NotFound
                    } else {
                        AppErrorKind::Io
                    },
                    "failed to resolve community profile path",
                )
            })?;
            require_regular_json(&canonical, None)?;
            // Classification is diagnostic only: the user-selected preview must
            // remain available even when settings or a stored tap are invalid.
            if let Ok(workspaces) = settings
                .load()
                .map_err(AppError::from)
                .and_then(|settings| current_workspaces(&taps, &settings.community_taps))
            {
                let classification = open_in_taps(&workspaces, &path);
                tracing::debug!(
                    inside_tap_workspace = classification.is_ok(),
                    "classified community import preview"
                );
            } else {
                tracing::debug!("community import preview classification unavailable");
            }
            Ok(preview_community_profile_import(&canonical)?)
        })
        .await
    }

    /// Previews a Classic catalog import without writing a profile or revision.
    pub async fn prepare_catalog_import(
        &self,
        path: PathBuf,
    ) -> Result<CatalogImportPreview, AppError> {
        let service = self.clone();
        run_blocking(move || {
            let manifest = service.read_classic_catalog_manifest(&path)?;
            let mut preview =
                preview_community_profile_contents(&manifest.path, &manifest.contents)?;
            preview.manifest.apply_trainer_hash(&mut preview.profile);
            Ok(CatalogImportPreview {
                profile: preview.profile,
                revision: sha256_hex(manifest.contents.as_bytes()),
            })
        })
        .await
    }

    /// Imports a regular JSON file authorized by a subscribed tap workspace.
    pub async fn import_profile(&self, path: PathBuf) -> Result<CommunityImportResult, AppError> {
        self.import_catalog_profile(path, None).await
    }

    /// Imports the same catalog manifest bytes as a previous Classic preview.
    pub async fn import_profile_at_revision(
        &self,
        path: PathBuf,
        expected_revision: String,
    ) -> Result<CommunityImportResult, AppError> {
        self.import_catalog_profile(path, Some(expected_revision))
            .await
    }

    async fn import_catalog_profile(
        &self,
        path: PathBuf,
        expected_revision: Option<String>,
    ) -> Result<CommunityImportResult, AppError> {
        let service = self.clone();
        let manifest = run_blocking(move || {
            let manifest = service.read_classic_catalog_manifest(&path)?;
            if expected_revision
                .is_some_and(|expected| sha256_hex(manifest.contents.as_bytes()) != expected)
            {
                return Err(AppError::new(
                    AppErrorKind::Conflict,
                    "The community profile changed. Open it again to review the new version.",
                ));
            }
            Ok(manifest)
        })
        .await?;
        self.writer
            .import_community(manifest.path, manifest.contents)
            .await
            .map(ProfileCommit::into_output)
    }

    fn read_classic_catalog_manifest(&self, path: &Path) -> Result<TapManifest, AppError> {
        let workspaces = current_workspaces(&self.taps, &self.settings.load()?.community_taps)?;
        read_tap_manifest(&workspaces, path)
    }
}
