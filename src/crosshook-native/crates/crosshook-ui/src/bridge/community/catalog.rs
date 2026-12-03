use std::path::PathBuf;

use crosshook_core::discovery::{catalog::CATALOG_MAX_LIMIT, CatalogQuery, FacetValue};
use crosshook_view_model::community::browse::{Facet, Facets, Page, Request, Row};
use crosshook_view_model::ServiceError;

use super::{run_on, AppCommunity, LocalFuture};

/// Catalog access used by Community Browse.
pub trait CatalogPort: 'static {
    /// Fetch the requested page from the local catalog.
    fn page(&self, request: &Request) -> LocalFuture<Result<Page, ServiceError>>;
}

impl CatalogPort for AppCommunity {
    fn page(&self, request: &Request) -> LocalFuture<Result<Page, ServiceError>> {
        let query = CatalogQuery {
            query: Some(request.filters.text.clone()),
            compatibility_bands: request.filters.compatibility.iter().cloned().collect(),
            loading_modes: request.filters.loading_mode.iter().cloned().collect(),
            game_titles: request.filters.game.iter().cloned().collect(),
            tap_urls: request.filters.tap.iter().cloned().collect(),
            limit: Some(CATALOG_MAX_LIMIT),
            offset: Some(request.offset),
        };
        let app = self.0.clone();
        let work = run_on(&self.0, async move {
            let catalog = app.services().community.browse_catalog(query).await?;
            let page = catalog.page;
            Ok::<_, ServiceError>(Page {
                rows: page
                    .entries
                    .into_iter()
                    .map(|entry| Row {
                        key: (entry.tap_url, entry.tap_local_path, entry.relative_path),
                        title: entry
                            .game_name
                            .unwrap_or_else(|| "Untitled profile".to_owned()),
                        trainer: entry.trainer_name,
                        compatibility: entry.compatibility_rating,
                        loading_mode: entry.trainer_loading_mode,
                        manifest: (!entry.manifest_path.is_empty())
                            .then(|| PathBuf::from(entry.manifest_path)),
                    })
                    .collect(),
                facets: Facets {
                    compatibility: facets(page.facets.compatibility_bands),
                    loading_modes: facets(page.facets.loading_modes),
                    games: facets(page.facets.game_titles),
                    taps: facets(page.facets.taps),
                },
                total: usize::try_from(page.total_count).unwrap_or_default(),
                offline: catalog.offline,
                degraded: page.degraded,
            })
        });
        Box::pin(async move { work.await? })
    }
}

fn facets(values: Vec<FacetValue>) -> Vec<Facet> {
    values
        .into_iter()
        .map(|facet| Facet {
            value: facet.value,
            count: facet.count,
        })
        .collect()
}
