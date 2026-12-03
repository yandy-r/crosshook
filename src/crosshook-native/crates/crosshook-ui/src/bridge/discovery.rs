//! Discover effects (M4-02, YAN-908): the catalog, external search and the
//! external source list, through `crosshook_app::services::discovery` (the
//! calls Classic's `discovery_catalog` / `discovery_search_external`
//! commands make) and the settings service for `discovery_enabled` and
//! `external_trainer_sources` (existing TOML keys).
//!
//! Offline gating stays in `DiscoveryService::search_external` (fresh or
//! stale cache only; `Unavailable` when nothing is cached). No discovery
//! call runs on the UI thread: every port call goes through
//! [`run_on`](super::session::run_on).

use std::rc::Rc;

use crosshook_app::bootstrap::BootstrappedApp;
use crosshook_app::AppError;
use crosshook_core::discovery::{
    CatalogEntry as CoreEntry, CatalogPage as CorePage, CatalogQuery as CoreQuery,
    ExternalTrainerSearchQuery, ExternalTrainerSourceSubscription,
};
use crosshook_view_model::discovery::{
    CatalogEntry, CatalogFacets, CatalogPage, CatalogQuery, CatalogSource,
    DiscoveryEffect as Effect, DiscoveryIntent as Intent, DiscoveryViewModel, ExternalResponse,
    ExternalResult, ExternalSource, FacetValue,
};
use crosshook_view_model::ServiceError;

use super::call::LocalFuture;
use super::effects::EffectRunner;
use super::session::run_on;
use super::Session;

/// The settings slice the page needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoverySettings {
    /// `discovery_enabled`.
    pub discovery_enabled: bool,
    /// `offline_mode`.
    pub offline: bool,
    /// The external sources.
    pub sources: Vec<ExternalSource>,
}

/// The service calls Discover needs.
pub trait DiscoveryPort: 'static {
    /// Reads the settings slice.
    fn load_settings(&self) -> LocalFuture<Result<DiscoverySettings, ServiceError>>;
    /// Persists `discovery_enabled = true`.
    fn enable_discovery(&self) -> LocalFuture<Result<(), ServiceError>>;
    /// Queries the catalog (degraded fallback inside the service).
    fn catalog(&self, query: CatalogQuery) -> LocalFuture<Result<CatalogPage, ServiceError>>;
    /// Searches external sources.
    fn search_external(
        &self,
        game_name: String,
        force_refresh: bool,
    ) -> LocalFuture<Result<ExternalResponse, ServiceError>>;
    /// Persists the whole external source list.
    fn save_sources(
        &self,
        sources: Vec<ExternalSource>,
    ) -> LocalFuture<Result<Vec<ExternalSource>, ServiceError>>;
}

/// The production port over the session's app.
#[derive(Clone)]
pub struct AppDiscovery {
    app: BootstrappedApp,
}

impl AppDiscovery {
    /// A port over the session's app.
    pub fn new(session: &Session) -> Self {
        Self {
            app: session.app().clone(),
        }
    }

    fn run<T: Send + 'static>(
        &self,
        work: impl std::future::Future<Output = Result<T, AppError>> + Send + 'static,
    ) -> LocalFuture<Result<T, ServiceError>> {
        let spawned = run_on(&self.app, work);
        Box::pin(async move { Ok(spawned.await??) })
    }
}

impl DiscoveryPort for AppDiscovery {
    fn load_settings(&self) -> LocalFuture<Result<DiscoverySettings, ServiceError>> {
        let settings = self.app.services().settings.clone();
        self.run(async move {
            let snapshot = settings.load().await?;
            Ok(DiscoverySettings {
                discovery_enabled: snapshot.data.discovery_enabled,
                offline: snapshot.data.offline_mode,
                sources: snapshot
                    .data
                    .external_trainer_sources
                    .into_iter()
                    .map(view_source)
                    .collect(),
            })
        })
    }

    fn enable_discovery(&self) -> LocalFuture<Result<(), ServiceError>> {
        let settings = self.app.services().settings.clone();
        self.run(async move {
            settings
                .update(|data| data.discovery_enabled = true)
                .await?;
            Ok(())
        })
    }

    fn catalog(&self, query: CatalogQuery) -> LocalFuture<Result<CatalogPage, ServiceError>> {
        let service = self.app.services().discovery.clone();
        self.run(async move {
            let page = service.catalog(core_query(query)).await?;
            Ok(view_page(page))
        })
    }

    fn search_external(
        &self,
        game_name: String,
        force_refresh: bool,
    ) -> LocalFuture<Result<ExternalResponse, ServiceError>> {
        let service = self.app.services().discovery.clone();
        self.run(async move {
            let response = service
                .search_external(ExternalTrainerSearchQuery {
                    game_name,
                    steam_app_id: None,
                    force_refresh: Some(force_refresh),
                })
                .await?;
            Ok(ExternalResponse {
                results: response
                    .results
                    .into_iter()
                    .map(|result| ExternalResult {
                        game_name: result.game_name,
                        source_name: result.source_name,
                        source_url: result.source_url,
                        pub_date: result.pub_date,
                        source: result.source,
                    })
                    .collect(),
                cached: response.cached,
                cache_age_secs: response.cache_age_secs,
                is_stale: response.is_stale,
                offline: response.offline,
            })
        })
    }

    fn save_sources(
        &self,
        sources: Vec<ExternalSource>,
    ) -> LocalFuture<Result<Vec<ExternalSource>, ServiceError>> {
        let settings = self.app.services().settings.clone();
        let core_sources: Vec<ExternalTrainerSourceSubscription> =
            sources.iter().map(core_source).collect();
        self.run(async move {
            let saved = settings
                .update(move |data| data.external_trainer_sources = core_sources)
                .await?;
            Ok(saved
                .external_trainer_sources
                .into_iter()
                .map(view_source)
                .collect())
        })
    }
}

fn core_query(query: CatalogQuery) -> CoreQuery {
    CoreQuery {
        query: query.query,
        game_titles: query.game_titles,
        loading_modes: query.loading_modes,
        compatibility_bands: query.compatibility_bands,
        tap_urls: query.tap_urls,
        limit: query.limit,
        offset: query.offset,
    }
}

fn view_page(page: CorePage) -> CatalogPage {
    CatalogPage {
        entries: page.entries.into_iter().map(view_entry).collect(),
        facets: CatalogFacets {
            game_titles: page
                .facets
                .game_titles
                .into_iter()
                .map(|f| FacetValue {
                    value: f.value,
                    count: f.count,
                })
                .collect(),
            loading_modes: page
                .facets
                .loading_modes
                .into_iter()
                .map(|f| FacetValue {
                    value: f.value,
                    count: f.count,
                })
                .collect(),
            compatibility_bands: page
                .facets
                .compatibility_bands
                .into_iter()
                .map(|f| FacetValue {
                    value: f.value,
                    count: f.count,
                })
                .collect(),
            taps: page
                .facets
                .taps
                .into_iter()
                .map(|f| FacetValue {
                    value: f.value,
                    count: f.count,
                })
                .collect(),
        },
        total_count: page.total_count,
        tap_count: page.tap_count,
        degraded: page.degraded,
    }
}

fn view_entry(entry: CoreEntry) -> CatalogEntry {
    CatalogEntry {
        tap_url: entry.tap_url,
        relative_path: entry.relative_path,
        manifest_path: entry.manifest_path,
        game_name: entry.game_name,
        game_version: entry.game_version,
        trainer_name: entry.trainer_name,
        trainer_version: entry.trainer_version,
        proton_version: entry.proton_version,
        compatibility_rating: entry.compatibility_rating,
        author: entry.author,
        description: entry.description,
        platform_tags: entry.platform_tags,
        trainer_loading_mode: entry.trainer_loading_mode,
        sources: entry
            .sources
            .into_iter()
            .map(|source| CatalogSource {
                source_name: source.source_name,
                source_url: source.source_url,
                sha256: source.sha256,
                trainer_version: source.trainer_version,
            })
            .collect(),
    }
}

fn view_source(source: ExternalTrainerSourceSubscription) -> ExternalSource {
    ExternalSource {
        source_id: source.source_id,
        display_name: source.display_name,
        base_url: source.base_url,
        source_type: source.source_type,
        enabled: source.enabled,
    }
}

fn core_source(source: &ExternalSource) -> ExternalTrainerSourceSubscription {
    ExternalTrainerSourceSubscription {
        source_id: source.source_id.clone(),
        display_name: source.display_name.clone(),
        base_url: source.base_url.clone(),
        source_type: source.source_type.clone(),
        enabled: source.enabled,
        extra: Default::default(),
    }
}

/// Runs Discover effects through a port.
pub struct DiscoveryEffects<P> {
    port: Rc<P>,
}

impl<P: DiscoveryPort> DiscoveryEffects<P> {
    /// Wraps `port`.
    pub fn new(port: P) -> Self {
        Self {
            port: Rc::new(port),
        }
    }
}

impl<P: DiscoveryPort> EffectRunner<DiscoveryViewModel> for DiscoveryEffects<P> {
    fn run(&self, effect: Effect) -> LocalFuture<Option<Intent>> {
        let port = self.port.clone();
        match effect {
            Effect::LoadSettings => Box::pin(async move {
                match port.load_settings().await {
                    Ok(settings) => Some(Intent::SettingsLoaded {
                        discovery_enabled: settings.discovery_enabled,
                        offline: settings.offline,
                        sources: settings.sources,
                    }),
                    // An unreadable settings file leaves the consent gate up;
                    // enabling re-reads through the service and reports there.
                    Err(_) => Some(Intent::SettingsLoaded {
                        discovery_enabled: false,
                        offline: false,
                        sources: Vec::new(),
                    }),
                }
            }),
            Effect::SaveDiscoveryEnabled => {
                Box::pin(
                    async move { Some(Intent::DiscoveryEnabled(port.enable_discovery().await)) },
                )
            }
            Effect::LoadCatalog {
                generation,
                append,
                query,
            } => Box::pin(async move {
                let result = port.catalog(query).await;
                Some(Intent::CatalogLoaded {
                    generation,
                    append,
                    result,
                })
            }),
            Effect::SearchExternal {
                generation,
                game_name,
                force_refresh,
            } => Box::pin(async move {
                let result = port.search_external(game_name, force_refresh).await;
                Some(Intent::ExternalLoaded { generation, result })
            }),
            Effect::SaveSources(sources) => {
                Box::pin(
                    async move { Some(Intent::SourcesSaved(port.save_sources(sources).await)) },
                )
            }
        }
    }
}

/// The production host: effects through [`AppDiscovery`] plus the
/// allow-listed link seam the result cards use.
pub fn discovery_host(session: &Session) -> crate::screens::discover::DiscoverHost {
    crate::screens::discover::DiscoverHost {
        runner: Rc::new(DiscoveryEffects::new(AppDiscovery::new(session))),
        links: super::external_links(session),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_query_and_sources_round_trip() {
        let query = core_query(CatalogQuery {
            query: Some("elden".to_owned()),
            game_titles: vec!["Elden Ring".to_owned()],
            loading_modes: Vec::new(),
            compatibility_bands: Vec::new(),
            tap_urls: Vec::new(),
            limit: Some(50),
            offset: Some(0),
        });
        assert_eq!(query.query.as_deref(), Some("elden"));
        let source = view_source(core_source(&ExternalSource {
            source_id: "fling".to_owned(),
            display_name: "FLiNG".to_owned(),
            base_url: "https://flingtrainer.com/".to_owned(),
            source_type: "wordpress_rss".to_owned(),
            enabled: true,
        }));
        assert_eq!(source.source_id, "fling");
        assert!(source.enabled);
    }
}
