use crosshook_core::discovery::{CatalogPage, CatalogQuery};
use crosshook_core::metadata::degraded_catalog_from_taps;

use super::{taps::normalize_taps, CommunityService};
use crate::services::run_blocking;
use crate::AppError;

/// A page of locally available Community entries and its offline context.
pub struct CommunityCatalog {
    /// Ranked entries and counts within the current subscriptions.
    pub page: CatalogPage,
    /// Whether Offline Mode is active.
    pub offline: bool,
}

impl CommunityService {
    /// Browse the current subscriptions without accessing the network.
    pub async fn browse_catalog(&self, query: CatalogQuery) -> Result<CommunityCatalog, AppError> {
        let service = self.clone();
        run_blocking(move || {
            let settings = service.settings.load()?;
            let workspaces: Vec<_> = normalize_taps(&settings.community_taps)
                .iter()
                .filter_map(|tap| service.taps.resolve_workspace(tap).ok())
                .collect();
            let page = service
                .metadata
                .query_subscribed_community_catalog(&query, &workspaces)
                .unwrap_or_else(|_| {
                    tracing::warn!("community catalog unavailable, using local tap checkouts");
                    // Without indexed HEAD metadata, a checkout cannot attest to a pin.
                    let taps: Vec<_> = workspaces
                        .into_iter()
                        .map(|workspace| workspace.subscription)
                        .filter(|tap| tap.pinned_commit.is_none())
                        .collect();
                    degraded_catalog_from_taps(&service.taps, &taps, &query)
                });
            Ok(CommunityCatalog {
                page,
                offline: settings.offline_mode,
            })
        })
        .await
    }
}
