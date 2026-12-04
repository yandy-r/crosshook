//! The stored (latest snapshot) version status of many profiles at once, for
//! list views such as the Library's cards.

use std::collections::HashMap;

use crosshook_core::metadata::VersionCorrelationStatus;

use super::status::status_from_str;
use super::VersionService;
use crate::error::{AppError, AppErrorKind};
use crate::services::run_blocking;

impl VersionService {
    /// The status stored with the latest snapshot of each named profile, by
    /// name. Profiles without a snapshot (or not registered in the metadata
    /// store) are absent. Two queries, whatever the number of profiles.
    ///
    /// # Errors
    /// `Unavailable` when the metadata store is off.
    pub async fn stored_statuses(
        &self,
        names: Vec<String>,
    ) -> Result<HashMap<String, VersionCorrelationStatus>, AppError> {
        if !self.metadata.is_available() {
            return Err(AppError::new(
                AppErrorKind::Unavailable,
                "metadata database is unavailable",
            ));
        }
        let metadata = self.metadata.clone();
        run_blocking(move || {
            let names_by_id: HashMap<String, String> = metadata
                .query_profile_ids_for_names(&names)
                .map_err(|e| AppError::from_metadata_validation("version", e))?
                .into_iter()
                .map(|(name, id)| (id, name))
                .collect();
            if names_by_id.is_empty() {
                return Ok(HashMap::new());
            }
            let rows = metadata
                .load_version_snapshots_for_profiles()
                .map_err(|e| AppError::from_metadata_validation("version", e))?;
            Ok(rows
                .into_iter()
                .filter_map(|row| {
                    names_by_id
                        .get(&row.profile_id)
                        .map(|name| (name.clone(), status_from_str(&row.status)))
                })
                .collect())
        })
        .await
    }
}
