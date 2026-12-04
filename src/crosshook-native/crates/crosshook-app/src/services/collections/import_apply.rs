//! Applies a reviewed collection preset import (Classic
//! `applyImportedCollection`): creates the collection, sets its description and
//! launch defaults, adds the matched and the chosen ambiguous profiles, and
//! deletes the new collection again if any step fails.

use crosshook_core::metadata::MetadataStore;
use crosshook_core::profile::CollectionImportPreview;

use super::crud::{require_available, store_error};
use super::CollectionsService;
use crate::services::run_blocking;
use crate::{AppError, AppErrorKind};

/// The user's answers in the import review.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportApply {
    /// The new collection's name (trimmed; must be unique, ignoring case).
    pub name: String,
    /// Its description; blank is none.
    pub description: Option<String>,
    /// One answer per ambiguous entry, in order: a candidate's profile name, or
    /// `None` to skip it.
    pub resolutions: Vec<Option<String>>,
}

impl CollectionsService {
    /// Creates the collection `preview` describes with the review's answers and
    /// returns its id. Writes nothing when a check fails; a failing write rolls
    /// the new collection back.
    ///
    /// # Errors
    /// `Validation` for a blank name, a wrong number of answers or an answer
    /// that is not one of that entry's candidates; `Conflict` for a taken name;
    /// `Unavailable` without a metadata store; the store's error otherwise
    /// (with the rollback's own failure appended when the rollback fails too).
    pub async fn apply_import(
        &self,
        preview: CollectionImportPreview,
        apply: ImportApply,
    ) -> Result<String, AppError> {
        require_available(&self.metadata, "importing a collection")?;
        let name = apply.name.trim().to_owned();
        if name.is_empty() {
            return Err(AppError::validation(
                "name",
                "Collection name must not be empty",
            ));
        }
        let picks = checked_picks(&preview, &apply.resolutions)?;
        let description = apply
            .description
            .map(|text| text.trim().to_owned())
            .filter(|text| !text.is_empty());
        let metadata = self.metadata.clone();
        run_blocking(move || {
            let taken = metadata
                .list_collections()
                .map_err(store_error)?
                .iter()
                .any(|row| row.name.to_lowercase() == name.to_lowercase());
            if taken {
                return Err(AppError::new(
                    AppErrorKind::Conflict,
                    format!("A collection named \"{name}\" already exists."),
                ));
            }
            let id = metadata.create_collection(&name).map_err(store_error)?;
            let members = preview
                .matched
                .iter()
                .map(|entry| entry.local_profile_name.clone())
                .chain(picks);
            match fill(&metadata, &id, description.as_deref(), &preview, members) {
                Ok(()) => Ok(id),
                Err(error) => Err(roll_back(&metadata, &id, error)),
            }
        })
        .await
    }
}

/// The chosen profile of each ambiguous entry, each checked against that entry's candidates.
fn checked_picks(
    preview: &CollectionImportPreview,
    resolutions: &[Option<String>],
) -> Result<Vec<String>, AppError> {
    if resolutions.len() != preview.ambiguous.len() {
        return Err(AppError::validation(
            "resolutions",
            "Ambiguous resolution count does not match preview.",
        ));
    }
    let mut picks = Vec::new();
    for (entry, answer) in preview.ambiguous.iter().zip(resolutions) {
        let Some(answer) = answer.as_deref().map(str::trim).filter(|a| !a.is_empty()) else {
            continue;
        };
        if !entry
            .candidates
            .iter()
            .any(|candidate| candidate.profile_name == answer)
        {
            return Err(AppError::validation(
                "resolutions",
                "A resolution is not one of its entry's candidates.",
            ));
        }
        picks.push(answer.to_owned());
    }
    Ok(picks)
}

fn fill(
    metadata: &MetadataStore,
    id: &str,
    description: Option<&str>,
    preview: &CollectionImportPreview,
    members: impl Iterator<Item = String>,
) -> Result<(), AppError> {
    if let Some(text) = description {
        metadata
            .update_collection_description(id, Some(text))
            .map_err(store_error)?;
    }
    if let Some(defaults) = &preview.manifest.defaults {
        let mut defaults = defaults.clone();
        // Unknown keys are never stored from a file (`set_defaults` drops them too).
        defaults.clear_extra();
        if !defaults.is_empty() {
            metadata
                .set_collection_defaults(id, Some(&defaults))
                .map_err(store_error)?;
        }
    }
    for profile in members {
        metadata
            .add_profile_to_collection(id, &profile)
            .map_err(store_error)?;
    }
    Ok(())
}

fn roll_back(metadata: &MetadataStore, id: &str, error: AppError) -> AppError {
    match metadata.delete_collection(id) {
        Ok(()) => error,
        Err(rollback) => {
            tracing::error!(%rollback, "collection import rollback failed");
            AppError::new(
                error.kind(),
                format!(
                    "{} (rollback also failed; a partial collection may remain and require manual cleanup)",
                    error.message()
                ),
            )
        }
    }
}
