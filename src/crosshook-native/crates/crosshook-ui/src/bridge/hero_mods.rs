//! Native mod registry calls on the app runtime.

use crosshook_app::services::ProfileModsResponse;
pub use crosshook_core::launch::{LaunchValidationIssue, ValidationSeverity};
pub use crosshook_core::mods::{
    DetectedModCandidate, DetectionScanReport, ModCategory, ModProvenance, ProfileModInput,
    ProfileModRecord,
};
use crosshook_view_model::ServiceError;

use gpui::App;
use std::path::PathBuf;

use crate::platform::links::LinkOpenError;

use super::{LocalFuture, Session};

/// Checks the same limits and normalization as the SQLite registry.
pub(crate) fn validate_draft(draft: &ProfileModInput) -> Result<(), String> {
    crosshook_core::metadata::validate_mod_input(draft)
        .map(drop)
        .map_err(|error| match error {
            crosshook_core::metadata::MetadataStoreError::Validation(message) => message,
            _ => "The mod entry could not be validated.".to_owned(),
        })
}

/// A registry mutation for one profile.
pub enum ModWrite {
    /// Add a record or replace the record with the given id.
    Save(Option<String>, ProfileModInput),
    /// Remove a registry entry by id.
    Remove(String),
}

/// Mod rows and the current trainer coexistence advisories.
pub struct ModsSnapshot {
    /// Registry availability and saved rows.
    pub registry: ProfileModsResponse,
    /// Backend messages or an analysis failure.
    pub advisories: Result<Vec<LaunchValidationIssue>, ServiceError>,
}

/// Service calls used by the native Mods panel.
pub trait ModsPort {
    /// Load the registry and advisories for a profile.
    fn read(&self, profile: String) -> LocalFuture<Result<ModsSnapshot, ServiceError>>;
    /// Run the supervised read-only detection job.
    fn detect(&self, profile: String) -> LocalFuture<Result<DetectionScanReport, ServiceError>>;
    /// Reveal a mod file or open its directory through the desktop portal.
    fn open_folder(&self, path: PathBuf, cx: &mut App) -> LocalFuture<Result<(), LinkOpenError>>;

    /// Persist a registry edit.
    fn write(&self, profile: String, write: ModWrite) -> LocalFuture<Result<(), ServiceError>>;

    /// Register candidates independently and return the failures by candidate index.
    fn register(
        &self,
        profile: String,
        candidates: Vec<(usize, ProfileModInput)>,
    ) -> LocalFuture<Result<Vec<(usize, String)>, ServiceError>>;
}

impl ModsPort for Session {
    fn read(&self, profile: String) -> LocalFuture<Result<ModsSnapshot, ServiceError>> {
        let mods = self.app().services().mods.clone();
        let work = self.run(async move {
            let registry = mods.list(profile.clone()).await?;
            let advisories = if registry.mods.iter().any(|entry| entry.enabled) {
                mods.analyze(profile).await.map_err(ServiceError::from)
            } else {
                Ok(Vec::new())
            };
            Ok::<_, crosshook_app::AppError>(ModsSnapshot {
                registry,
                advisories,
            })
        });
        Box::pin(async move { Ok(work.await??) })
    }

    fn detect(&self, profile: String) -> LocalFuture<Result<DetectionScanReport, ServiceError>> {
        let mods = self.app().services().mods.clone();
        let work = self.run(async move { mods.detect(profile).await });
        Box::pin(async move { Ok(work.await??) })
    }

    fn open_folder(&self, path: PathBuf, cx: &mut App) -> LocalFuture<Result<(), LinkOpenError>> {
        let parent = super::portal_parent::parent_for_active_window(cx);
        let session = self.clone();
        Box::pin(async move {
            let parent = parent.await;
            session
                .run(async move { super::portals::open_mod_location(path, parent.as_ref()).await })
                .await
                .unwrap_or(Err(LinkOpenError::Failed))
        })
    }

    fn write(&self, profile: String, write: ModWrite) -> LocalFuture<Result<(), ServiceError>> {
        let mods = self.app().services().mods.clone();
        let work = self.run(async move {
            match write {
                ModWrite::Save(Some(id), input) => mods.update(profile, id, input).await.map(drop),
                ModWrite::Save(None, input) => mods.add(profile, input).await.map(drop),
                ModWrite::Remove(id) => mods.remove(profile, id).await,
            }
        });
        Box::pin(async move { Ok(work.await??) })
    }

    fn register(
        &self,
        profile: String,
        candidates: Vec<(usize, ProfileModInput)>,
    ) -> LocalFuture<Result<Vec<(usize, String)>, ServiceError>> {
        let mods = self.app().services().mods.clone();
        Box::pin(self.run(async move {
            let mut failures = Vec::new();
            for (index, input) in candidates {
                if let Err(error) = mods.add(profile.clone(), input).await {
                    failures.push((index, ServiceError::from(error).message));
                }
            }
            failures
        }))
    }
}
