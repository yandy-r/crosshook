//! The Discover page and TrainerDiscovery modal (M4-02, YAN-908): trainer
//! catalog search with single-select facets, show-more paging, external
//! search and external source management.
//!
//! Storage: facet selection, query and paging are runtime-only; the external
//! source list and `discovery_enabled` live in TOML settings (existing keys,
//! written by the bridge through the settings service); the catalog cache is
//! the backend's SQLite metadata (no schema change).

mod intent;
mod model;

pub use intent::{DiscoveryEffect, DiscoveryIntent, Notice};
pub use model::*;

use crate::ViewModel;

/// The Discover page / modal state.
#[derive(Debug, Clone, Default)]
pub struct DiscoveryViewModel {
    settings_seen: bool,
    discovery_enabled: bool,
    offline: bool,
    sources: Vec<ExternalSource>,
    search_text: String,
    query: CatalogQuery,
    entries: Vec<CatalogEntry>,
    facets: CatalogFacets,
    total_count: i64,
    tap_count: i64,
    degraded: bool,
    has_page: bool,
    loading: bool,
    catalog_generation: u64,
    external: Option<ExternalResponse>,
    external_loading: bool,
    external_error: Option<String>,
    external_generation: u64,
    selected: Option<SelectedTrainer>,
    notice: Option<Notice>,
    notice_seq: u64,
}

impl DiscoveryViewModel {
    /// Whether the settings have been read.
    pub fn settings_seen(&self) -> bool {
        self.settings_seen
    }

    /// Whether trainer discovery is enabled (the consent gate is hidden).
    pub fn discovery_enabled(&self) -> bool {
        self.discovery_enabled
    }

    /// Whether CrossHook is offline.
    pub fn offline(&self) -> bool {
        self.offline
    }

    /// The external sources.
    pub fn sources(&self) -> &[ExternalSource] {
        &self.sources
    }

    /// The raw search input.
    pub fn search_text(&self) -> &str {
        &self.search_text
    }

    /// The current catalog query.
    pub fn query(&self) -> &CatalogQuery {
        &self.query
    }

    /// The loaded rows.
    pub fn entries(&self) -> &[CatalogEntry] {
        &self.entries
    }

    /// Facet counts of the last page.
    pub fn facets(&self) -> &CatalogFacets {
        &self.facets
    }

    /// Post-filter total.
    pub fn total_count(&self) -> i64 {
        self.total_count
    }

    /// Distinct taps.
    pub fn tap_count(&self) -> i64 {
        self.tap_count
    }

    /// The catalog is degraded (metadata DB unavailable).
    pub fn degraded(&self) -> bool {
        self.degraded
    }

    /// A catalog page has arrived at least once.
    pub fn has_page(&self) -> bool {
        self.has_page
    }

    /// A catalog load is in flight.
    pub fn loading(&self) -> bool {
        self.loading
    }

    /// The external answer.
    pub fn external(&self) -> Option<&ExternalResponse> {
        self.external.as_ref()
    }

    /// An external search is in flight.
    pub fn external_loading(&self) -> bool {
        self.external_loading
    }

    /// The external search error text.
    pub fn external_error(&self) -> Option<&str> {
        self.external_error.as_deref()
    }

    /// The chosen trainer (the modal's typed result).
    pub fn selected(&self) -> Option<&SelectedTrainer> {
        self.selected.as_ref()
    }

    /// The current notice.
    pub fn notice(&self) -> Option<&Notice> {
        self.notice.as_ref()
    }

    /// Whether any facet or the search text filters the catalog.
    pub fn has_active_filters(&self) -> bool {
        !self.search_text.trim().is_empty()
            || !self.query.game_titles.is_empty()
            || !self.query.loading_modes.is_empty()
            || !self.query.compatibility_bands.is_empty()
            || !self.query.tap_urls.is_empty()
    }

    /// The selection of one facet dimension.
    pub fn facet_selection(&self, key: FacetKey) -> Option<&str> {
        match key {
            FacetKey::GameTitle => self.query.game_titles.first(),
            FacetKey::LoadingMode => self.query.loading_modes.first(),
            FacetKey::Compatibility => self.query.compatibility_bands.first(),
            FacetKey::Tap => self.query.tap_urls.first(),
        }
        .map(String::as_str)
    }

    /// More rows exist than are loaded.
    pub fn can_show_more(&self) -> bool {
        (self.entries.len() as i64) < self.total_count && !self.loading
    }

    /// Starts a catalog load for the current query and returns its effect.
    fn load_catalog(&mut self, append: bool) -> DiscoveryEffect {
        self.catalog_generation += 1;
        self.loading = true;
        let mut query = self.query.clone();
        query.limit = Some(PAGE_SIZE);
        query.offset = if append {
            Some(u32::try_from(self.entries.len()).unwrap_or(u32::MAX))
        } else {
            Some(0)
        };
        DiscoveryEffect::LoadCatalog {
            generation: self.catalog_generation,
            append,
            query,
        }
    }

    /// Starts an external search for the current search text.
    fn load_external(&mut self, force_refresh: bool) -> Option<DiscoveryEffect> {
        let game_name = self.search_text.trim().to_owned();
        if game_name.is_empty() || !self.sources.iter().any(|source| source.enabled) {
            self.external_loading = false;
            return None;
        }
        self.external_generation += 1;
        self.external_loading = true;
        self.external_error = None;
        Some(DiscoveryEffect::SearchExternal {
            generation: self.external_generation,
            game_name,
            force_refresh,
        })
    }

    fn notify(&mut self, text: impl Into<String>, error: bool) {
        self.notice_seq += 1;
        self.notice = Some(Notice {
            seq: self.notice_seq,
            text: text.into(),
            error,
        });
    }

    fn set_facet(&mut self, key: FacetKey, value: Option<String>) {
        let slot = match key {
            FacetKey::GameTitle => &mut self.query.game_titles,
            FacetKey::LoadingMode => &mut self.query.loading_modes,
            FacetKey::Compatibility => &mut self.query.compatibility_bands,
            FacetKey::Tap => &mut self.query.tap_urls,
        };
        *slot = value.into_iter().collect();
    }
}

impl ViewModel for DiscoveryViewModel {
    type Intent = DiscoveryIntent;
    type Effect = DiscoveryEffect;

    fn reduce(&mut self, intent: DiscoveryIntent) -> Vec<DiscoveryEffect> {
        match intent {
            DiscoveryIntent::Mount => vec![DiscoveryEffect::LoadSettings],
            DiscoveryIntent::SettingsLoaded {
                discovery_enabled,
                offline,
                sources,
            } => {
                self.settings_seen = true;
                self.discovery_enabled = discovery_enabled;
                self.offline = offline;
                self.sources = sources;
                if discovery_enabled {
                    let catalog = self.load_catalog(false);
                    let external = self.load_external(false);
                    std::iter::once(catalog).chain(external).collect()
                } else {
                    Vec::new()
                }
            }
            DiscoveryIntent::EnableDiscovery => vec![DiscoveryEffect::SaveDiscoveryEnabled],
            DiscoveryIntent::DiscoveryEnabled(result) => match result {
                Ok(()) => {
                    self.discovery_enabled = true;
                    let catalog = self.load_catalog(false);
                    let external = self.load_external(false);
                    std::iter::once(catalog).chain(external).collect()
                }
                Err(error) => {
                    self.notify(error.message, true);
                    Vec::new()
                }
            },
            DiscoveryIntent::SearchChanged(text) => {
                if text == self.search_text {
                    return Vec::new();
                }
                self.search_text = text;
                let trimmed = self.search_text.trim().to_owned();
                self.query.query = (!trimmed.is_empty()).then_some(trimmed);
                let catalog = self.load_catalog(false);
                let external = self.load_external(false);
                std::iter::once(catalog).chain(external).collect()
            }
            DiscoveryIntent::SetFacet(key, value) => {
                if self.facet_selection(key) == value.as_deref() {
                    return Vec::new();
                }
                self.set_facet(key, value);
                vec![self.load_catalog(false)]
            }
            DiscoveryIntent::ClearFilters => {
                self.query.game_titles.clear();
                self.query.loading_modes.clear();
                self.query.compatibility_bands.clear();
                self.query.tap_urls.clear();
                vec![self.load_catalog(false)]
            }
            DiscoveryIntent::ShowMore => {
                if self.can_show_more() {
                    vec![self.load_catalog(true)]
                } else {
                    Vec::new()
                }
            }
            DiscoveryIntent::CatalogLoaded {
                generation,
                append,
                result,
            } => {
                if generation != self.catalog_generation {
                    return Vec::new();
                }
                self.loading = false;
                match result {
                    Ok(page) => {
                        if append {
                            let mut fresh: Vec<CatalogEntry> = page
                                .entries
                                .into_iter()
                                .filter(|entry| {
                                    !self.entries.iter().any(|e| e.key() == entry.key())
                                })
                                .collect();
                            self.entries.append(&mut fresh);
                        } else {
                            self.entries = page.entries;
                        }
                        self.facets = page.facets;
                        self.total_count = page.total_count;
                        self.tap_count = page.tap_count;
                        self.degraded = page.degraded;
                        self.has_page = true;
                    }
                    Err(error) => self.notify(error.message, true),
                }
                Vec::new()
            }
            DiscoveryIntent::ExternalLoaded { generation, result } => {
                if generation != self.external_generation {
                    return Vec::new();
                }
                self.external_loading = false;
                match result {
                    Ok(response) => {
                        self.offline = response.offline || self.offline;
                        self.external = Some(response);
                        self.external_error = None;
                    }
                    Err(error) => self.external_error = Some(error.message),
                }
                Vec::new()
            }
            DiscoveryIntent::RetryExternal => self.load_external(true).into_iter().collect(),
            DiscoveryIntent::AddSource {
                display_name,
                base_url,
            } => {
                let name = display_name.trim().to_owned();
                let url = base_url.trim().to_owned();
                if name.is_empty() {
                    self.notify("Give the source a name.", true);
                    return Vec::new();
                }
                if !url.starts_with("https://") || url.len() < "https://x".len() {
                    self.notify("External sources must use an https URL.", true);
                    return Vec::new();
                }
                let source_id = source_id_for(&name);
                if source_id.is_empty() || self.sources.iter().any(|s| s.source_id == source_id) {
                    self.notify("A source with that name already exists.", true);
                    return Vec::new();
                }
                let mut sources = self.sources.clone();
                sources.push(ExternalSource {
                    source_id,
                    display_name: name,
                    base_url: url,
                    source_type: "wordpress_rss".to_owned(),
                    enabled: true,
                });
                vec![DiscoveryEffect::SaveSources(sources)]
            }
            DiscoveryIntent::RemoveSource(source_id) => {
                let sources: Vec<ExternalSource> = self
                    .sources
                    .iter()
                    .filter(|s| s.source_id != source_id)
                    .cloned()
                    .collect();
                if sources.len() == self.sources.len() {
                    Vec::new()
                } else {
                    vec![DiscoveryEffect::SaveSources(sources)]
                }
            }
            DiscoveryIntent::SetSourceEnabled(source_id, enabled) => {
                let mut sources = self.sources.clone();
                let Some(source) = sources.iter_mut().find(|s| s.source_id == source_id) else {
                    return Vec::new();
                };
                if source.enabled == enabled {
                    return Vec::new();
                }
                source.enabled = enabled;
                vec![DiscoveryEffect::SaveSources(sources)]
            }
            DiscoveryIntent::SourcesSaved(result) => match result {
                Ok(sources) => {
                    self.sources = sources;
                    self.notify("External sources saved.", false);
                    Vec::new()
                }
                Err(error) => {
                    self.notify(error.message, true);
                    Vec::new()
                }
            },
            DiscoveryIntent::SelectEntry(key) => {
                if let Some(entry) = self.entries.iter().find(|e| e.key() == key) {
                    self.selected = Some(SelectedTrainer {
                        entry_key: key,
                        game_name: entry.game_label().to_owned(),
                        trainer_name: entry.trainer_name.clone(),
                        manifest_path: entry.manifest_path.clone(),
                        source_url: entry.sources.first().map(|s| s.source_url.clone()),
                    });
                }
                Vec::new()
            }
            DiscoveryIntent::DismissNotice => {
                self.notice = None;
                Vec::new()
            }
        }
    }
}

#[cfg(test)]
mod tests;
