//! The Discover page and TrainerDiscovery modal (M4-02, YAN-908): trainer
//! catalog search with single-select facets, show-more paging, external
//! search and external source management.
//!
//! Parity oracle: Classic `DiscoverPage.tsx`, `TrainerDiscoveryPanel.tsx`,
//! `components/discovery/*`, `ExternalResultsSection.tsx` and
//! `lib/loadingModes.ts` (labels in [`loading_mode_label`]).
//!
//! Storage: facet selection, query and paging are runtime-only; the external
//! source list and `discovery_enabled` live in TOML settings (existing keys,
//! written by the bridge through the settings service); the catalog cache is
//! the backend's SQLite metadata (no schema change).

use crate::{ServiceError, ViewModel};

/// Rows per catalog page (core's `CATALOG_DEFAULT_LIMIT`).
pub const PAGE_SIZE: u32 = 50;
/// Game-title facet options shown before the selected one is pinned in.
pub const TITLE_MENU_CAP: usize = 20;
/// The degraded-catalog banner text (Classic `DiscoveryDegradedBanner`).
pub const DEGRADED_MESSAGE: &str = "Trainer catalog is running in reduced mode (metadata database unavailable). Results are served from in-memory tap data.";

/// One facet dimension. Classic is single-select per dimension: choosing a
/// value replaces the dimension's selection, choosing it again (or the
/// "All" option) clears it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FacetKey {
    /// Game title.
    GameTitle,
    /// Trainer loading mode.
    LoadingMode,
    /// Compatibility band.
    Compatibility,
    /// Source tap.
    Tap,
}

/// Human label for a trainer loading mode (Classic `LOADING_MODE_LABELS`).
pub fn loading_mode_label(mode: Option<&str>) -> &'static str {
    match mode {
        Some("source_directory") => "Run from current directory",
        Some("copy_to_prefix") => "Copy into prefix",
        _ => "Unknown",
    }
}

/// The normalized loading-mode bucket of an entry.
pub fn loading_mode_bucket(mode: Option<&str>) -> &'static str {
    match mode {
        Some("source_directory") => "source_directory",
        Some("copy_to_prefix") => "copy_to_prefix",
        _ => "unknown",
    }
}

/// The compatibility band of an entry (unknown ratings bucket to `unknown`).
pub fn compatibility_band(rating: Option<&str>) -> &'static str {
    match rating {
        Some("platinum") => "platinum",
        Some("working") => "working",
        Some("partial") => "partial",
        Some("broken") => "broken",
        _ => "unknown",
    }
}

/// Display label for a compatibility band.
pub fn band_label(band: &str) -> &'static str {
    match band {
        "platinum" => "Platinum",
        "working" => "Working",
        "partial" => "Partial",
        "broken" => "Broken",
        _ => "Unknown",
    }
}

/// Fixed facet order for loading modes (Classic `LOADING_MODE_ORDER`).
pub const LOADING_MODE_ORDER: [&str; 3] = ["source_directory", "copy_to_prefix", "unknown"];
/// Fixed facet order for compatibility bands (core `COMPATIBILITY_BAND_ORDER`).
pub const BAND_ORDER: [&str; 5] = ["platinum", "working", "partial", "broken", "unknown"];

/// Short tap label: the last path segment without a `.git` suffix.
pub fn short_tap_label(tap_url: &str) -> String {
    tap_url
        .split('/')
        .rfind(|part| !part.is_empty())
        .map(|part| part.strip_suffix(".git").unwrap_or(part).to_owned())
        .unwrap_or_else(|| tap_url.to_owned())
}

/// A "Get Trainer" source attached to a catalog entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogSource {
    /// Display name.
    pub source_name: String,
    /// External URL (opened only through the allow-list seam).
    pub source_url: String,
    /// SHA-256 hex, when published.
    pub sha256: Option<String>,
    /// Trainer version, when known.
    pub trainer_version: Option<String>,
}

/// One catalog row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogEntry {
    /// Tap URL.
    pub tap_url: String,
    /// Path inside the tap; empty for synthesized source-only entries.
    pub relative_path: String,
    /// Manifest path; empty means nothing to import.
    pub manifest_path: String,
    /// Game name.
    pub game_name: Option<String>,
    /// Game version.
    pub game_version: Option<String>,
    /// Trainer name.
    pub trainer_name: Option<String>,
    /// Trainer version.
    pub trainer_version: Option<String>,
    /// Proton version.
    pub proton_version: Option<String>,
    /// Compatibility rating string.
    pub compatibility_rating: Option<String>,
    /// Author.
    pub author: Option<String>,
    /// Description.
    pub description: Option<String>,
    /// Space-joined platform tags.
    pub platform_tags: Option<String>,
    /// Trainer loading mode.
    pub trainer_loading_mode: Option<String>,
    /// Attached sources.
    pub sources: Vec<CatalogSource>,
}

impl CatalogEntry {
    /// Stable list key (`${tapUrl}::${relativePath}`, Classic `catalogEntryKey`).
    pub fn key(&self) -> String {
        format!("{}::{}", self.tap_url, self.relative_path)
    }

    /// Display title.
    pub fn game_label(&self) -> &str {
        self.game_name.as_deref().unwrap_or("Untitled profile")
    }
}

/// One facet value with its count.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FacetValue {
    /// The value.
    pub value: String,
    /// Matching rows.
    pub count: i64,
}

/// Facet counts of a catalog page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CatalogFacets {
    /// Game titles.
    pub game_titles: Vec<FacetValue>,
    /// Loading modes.
    pub loading_modes: Vec<FacetValue>,
    /// Compatibility bands.
    pub compatibility_bands: Vec<FacetValue>,
    /// Taps.
    pub taps: Vec<FacetValue>,
}

/// One catalog page (a replace page, or one show-more page to append).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogPage {
    /// Rows.
    pub entries: Vec<CatalogEntry>,
    /// Facet counts (post-filter semantics owned by the backend pass).
    pub facets: CatalogFacets,
    /// Post-filter, pre-pagination total.
    pub total_count: i64,
    /// Distinct taps in the unfiltered corpus.
    pub tap_count: i64,
    /// Served from in-memory tap data because the metadata DB failed.
    pub degraded: bool,
}

/// The catalog query the bridge sends to the discovery service.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CatalogQuery {
    /// Text query.
    pub query: Option<String>,
    /// Selected game titles (0 or 1 in the single-select UI).
    pub game_titles: Vec<String>,
    /// Selected loading modes.
    pub loading_modes: Vec<String>,
    /// Selected compatibility bands.
    pub compatibility_bands: Vec<String>,
    /// Selected tap URLs.
    pub tap_urls: Vec<String>,
    /// Page size.
    pub limit: Option<u32>,
    /// Row offset.
    pub offset: Option<u32>,
}

/// One external (online) trainer result.
#[derive(Debug, Clone, PartialEq)]
pub struct ExternalResult {
    /// Game name.
    pub game_name: String,
    /// Source display name.
    pub source_name: String,
    /// External URL.
    pub source_url: String,
    /// Publication date text.
    pub pub_date: Option<String>,
    /// Source id.
    pub source: String,
}

/// External search answer.
#[derive(Debug, Clone, PartialEq)]
pub struct ExternalResponse {
    /// Results.
    pub results: Vec<ExternalResult>,
    /// Served from cache.
    pub cached: bool,
    /// Cache age in seconds.
    pub cache_age_secs: Option<i64>,
    /// Cache may be outdated.
    pub is_stale: bool,
    /// CrossHook is offline.
    pub offline: bool,
}

/// A user-managed external trainer source (TOML `external_trainer_sources`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalSource {
    /// Stable id.
    pub source_id: String,
    /// Display name.
    pub display_name: String,
    /// Base URL (HTTPS).
    pub base_url: String,
    /// Parser variant.
    pub source_type: String,
    /// Participates in searches.
    pub enabled: bool,
}

/// The typed result the TrainerDiscovery modal hands its caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectedTrainer {
    /// Catalog key of the chosen entry.
    pub entry_key: String,
    /// Game name.
    pub game_name: String,
    /// Trainer name, when known.
    pub trainer_name: Option<String>,
    /// Manifest path (empty for source-only entries).
    pub manifest_path: String,
    /// First source URL, when the entry has sources.
    pub source_url: Option<String>,
}

/// Derives a source id from a display name (lowercase slug).
pub fn source_id_for(display_name: &str) -> String {
    let slug: String = display_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    slug.trim_matches('-').to_owned()
}

/// User and service input.
#[derive(Debug, Clone, PartialEq)]
pub enum DiscoveryIntent {
    /// The page/modal opened: load settings, then the catalog when enabled.
    Mount,
    /// Settings read: gate, offline flag and the source list.
    SettingsLoaded {
        /// `discovery_enabled`.
        discovery_enabled: bool,
        /// `offline_mode`.
        offline: bool,
        /// The external sources.
        sources: Vec<ExternalSource>,
    },
    /// The user accepted the consent dialog.
    EnableDiscovery,
    /// Discovery was enabled (or enabling failed).
    DiscoveryEnabled(Result<(), ServiceError>),
    /// The search text changed (raw input; trimmed into the query).
    SearchChanged(String),
    /// A facet was picked (`None` = the "All" option / chip removed).
    SetFacet(FacetKey, Option<String>),
    /// All facet selections cleared.
    ClearFilters,
    /// Show the next catalog page.
    ShowMore,
    /// A catalog page arrived.
    CatalogLoaded {
        /// Generation this answers; stale answers are ignored.
        generation: u64,
        /// Whether rows append (show-more) or replace.
        append: bool,
        /// The page or the service error.
        result: Result<CatalogPage, ServiceError>,
    },
    /// An external search answer arrived.
    ExternalLoaded {
        /// Generation this answers.
        generation: u64,
        /// The answer or the service error (offline with no cache included).
        result: Result<ExternalResponse, ServiceError>,
    },
    /// Retry the external search (force refresh).
    RetryExternal,
    /// Add an external source (validated before any save effect).
    AddSource {
        /// Display name.
        display_name: String,
        /// Base URL.
        base_url: String,
    },
    /// Remove an external source by id.
    RemoveSource(String),
    /// Enable or disable an external source.
    SetSourceEnabled(String, bool),
    /// The source list was saved (or saving failed).
    SourcesSaved(Result<Vec<ExternalSource>, ServiceError>),
    /// A row was chosen (the modal's typed result; the page records it too).
    SelectEntry(String),
    /// Dismiss the current notice.
    DismissNotice,
}

/// Service calls, as data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiscoveryEffect {
    /// Read `discovery_enabled`, `offline_mode` and the sources.
    LoadSettings,
    /// Persist `discovery_enabled = true`.
    SaveDiscoveryEnabled,
    /// Query the catalog.
    LoadCatalog {
        /// Echoed in `CatalogLoaded`.
        generation: u64,
        /// Append (show-more) or replace.
        append: bool,
        /// The query.
        query: CatalogQuery,
    },
    /// Search external sources for a game name.
    SearchExternal {
        /// Echoed in `ExternalLoaded`.
        generation: u64,
        /// The game/search name.
        game_name: String,
        /// Bypass the cache.
        force_refresh: bool,
    },
    /// Persist the whole external source list.
    SaveSources(Vec<ExternalSource>),
}

/// A transient notice (shown as a toast/banner by the screen).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// Monotonic id, so the screen shows each notice once.
    pub seq: u64,
    /// Text.
    pub text: String,
    /// Error (red) or info.
    pub error: bool,
}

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
