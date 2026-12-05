//! Preparation and commit of an interactive Community import.

use std::path::{Path, PathBuf};

use crosshook_core::community::CommunityTapWorkspace;
use crosshook_core::profile::{
    preview_community_profile_contents, CommunityImportPreview, GameProfile, ProfileStore,
};

use super::containment::{open_in_taps, read_contained_manifest};
use super::review_policy::{reset_settings, reviewed_import_draft};
use super::taps::current_workspaces;
use super::CommunityService;
use crate::services::run_blocking;
use crate::{AppError, AppErrorKind};

/// A reviewed manifest, with its original catalog path when it came from a tap.
#[derive(Clone)]
pub struct CommunityImportReview {
    preview: CommunityImportPreview,
    catalog_path: Option<PathBuf>,
    reset_settings: Vec<&'static str>,
}

impl CommunityImportReview {
    fn new(mut preview: CommunityImportPreview, catalog_path: Option<PathBuf>) -> Self {
        // Project the original values before the Classic preview's hydration
        // can fold local overrides into editable paths and dependencies.
        // Keep the original manifest intact for the catalog recheck on save.
        let mut source = preview.manifest.profile.clone();
        preview.manifest.apply_trainer_hash(&mut source);
        let approved = reviewed_import_draft(&source);
        let reset_settings = reset_settings(&source, &approved);
        preview.required_prefix_deps = approved.trainer.required_protontricks.clone();
        preview.profile = approved;
        Self {
            preview,
            catalog_path,
            reset_settings,
        }
    }

    /// Metadata and initial draft shown during review.
    pub fn preview(&self) -> &CommunityImportPreview {
        &self.preview
    }

    /// Sanitized, static labels of settings omitted from the source profile.
    pub fn reset_settings(&self) -> &[&'static str] {
        &self.reset_settings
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
        profile: GameProfile,
    ) -> Result<(), AppError> {
        let name = ProfileStore::validate_profile_name(&name)?;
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
        // Enforce the same policy independently of the editor and validation.
        let profile = reviewed_import_draft(&profile);
        self.writer.create(name, profile).await?;
        Ok(())
    }

    fn read_catalog_review(&self, path: &Path) -> Result<CommunityImportPreview, AppError> {
        let workspaces = current_workspaces(&self.taps, &self.settings.load()?.community_taps)?;
        let contained = open_in_taps(&workspaces, path)?;
        if !is_direct_catalog_path(&workspaces, path, &contained.path) {
            return Err(AppError::validation(
                "path",
                "Select a regular profile directly inside a subscribed tap workspace.",
            ));
        }
        let manifest = read_contained_manifest(contained)?;
        Ok(preview_community_profile_contents(
            &manifest.path,
            &manifest.contents,
        )?)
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
