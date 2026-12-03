//! Preparation and commit of an interactive Community import.

use std::path::{Path, PathBuf};

use crosshook_core::community::CommunityTapWorkspace;
use crosshook_core::profile::{
    preview_community_profile_import, CommunityImportPreview, GameProfile, ProfileStore,
};

use super::containment::{contain_in_taps, require_regular_json};
use super::taps::current_workspaces;
use super::CommunityService;
use crate::services::run_blocking;
use crate::{AppError, AppErrorKind};

/// A reviewed manifest, with its original catalog path when it came from a tap.
#[derive(Clone)]
pub struct CommunityImportReview {
    preview: CommunityImportPreview,
    catalog_path: Option<PathBuf>,
    removed_launch_environment: bool,
}

impl CommunityImportReview {
    fn new(mut preview: CommunityImportPreview, catalog_path: Option<PathBuf>) -> Self {
        let removed_launch_environment = !preview.profile.launch.custom_env_vars.is_empty();
        // Review and validation use the sanitized draft. Keep the original
        // manifest intact for the catalog authorization check at save time.
        preview.profile.launch.custom_env_vars.clear();
        Self {
            preview,
            catalog_path,
            removed_launch_environment,
        }
    }

    /// Metadata and initial draft shown during review.
    pub fn preview(&self) -> &CommunityImportPreview {
        &self.preview
    }

    /// Whether the source supplied a custom launch environment.
    pub fn removed_launch_environment(&self) -> bool {
        self.removed_launch_environment
    }
}

impl CommunityService {
    /// Prepares a manifest that the Community catalog identified.
    pub async fn prepare_catalog_review(
        &self,
        path: PathBuf,
    ) -> Result<CommunityImportReview, AppError> {
        let service = self.clone();
        run_blocking(move || {
            let preview = service.read_catalog_review(&path)?;
            Ok(CommunityImportReview::new(preview, Some(path)))
        })
        .await
    }

    /// Prepares a local manifest selected through the file chooser.
    pub async fn prepare_file_review(
        &self,
        path: PathBuf,
    ) -> Result<CommunityImportReview, AppError> {
        Ok(CommunityImportReview::new(
            self.prepare_import(path).await?,
            None,
        ))
    }

    /// Saves the edited draft under a new profile name. A catalog import
    /// must still match the manifest the user reviewed and a subscribed tap.
    pub async fn save_reviewed_import(
        &self,
        review: CommunityImportReview,
        name: String,
        mut profile: GameProfile,
    ) -> Result<(), AppError> {
        let name = ProfileStore::validate_profile_name(&name)?;
        review.preview.manifest.apply_trainer_hash(&mut profile);
        if let Some(path) = review.catalog_path {
            let service = self.clone();
            run_blocking(move || {
                let latest = service.read_catalog_review(&path)?;
                if latest.manifest != review.preview.manifest
                    || latest.source_path != review.preview.source_path
                {
                    return Err(AppError::new(
                        AppErrorKind::Conflict,
                        "The community profile changed. Open it again to review the new version.",
                    ));
                }
                Ok(())
            })
            .await?;
        }
        // The editor has no environment review in this flow. Enforce the
        // import policy at the write boundary even for a modified draft.
        profile.launch.custom_env_vars.clear();
        self.writer.create(name, profile).await?;
        Ok(())
    }

    fn read_catalog_review(&self, path: &Path) -> Result<CommunityImportPreview, AppError> {
        let workspaces = current_workspaces(&self.taps, &self.settings.load()?.community_taps)?;
        let canonical = contain_in_taps(&workspaces, path)?;
        if !is_direct_catalog_path(&workspaces, path, &canonical) {
            return Err(AppError::validation(
                "path",
                "Select a regular profile directly inside a subscribed tap workspace.",
            ));
        }
        require_regular_json(&canonical)?;
        Ok(preview_community_profile_import(&canonical)?)
    }
}

fn is_direct_catalog_path(
    workspaces: &[CommunityTapWorkspace],
    path: &Path,
    canonical: &Path,
) -> bool {
    workspaces.iter().any(|workspace| {
        path.strip_prefix(&workspace.local_path)
            .ok()
            .zip(workspace.local_path.canonicalize().ok())
            .is_some_and(|(relative, root)| root.join(relative) == canonical)
    })
}
