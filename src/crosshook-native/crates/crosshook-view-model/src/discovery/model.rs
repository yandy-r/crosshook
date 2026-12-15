//! Catalog and external-search data: page constants, facet labels, catalog
//! rows and pages, the catalog query and external sources.

/// Rows per catalog page (core's `CATALOG_DEFAULT_LIMIT`).
pub const PAGE_SIZE: u32 = 50;
/// Game-title facet options shown before the selected one is pinned in.
pub const TITLE_MENU_CAP: usize = 20;
/// The degraded-catalog banner text.
pub const DEGRADED_MESSAGE: &str = "Trainer catalog is running in reduced mode (metadata database unavailable). Results are served from in-memory tap data.";

/// One facet dimension. Facets are single-select per dimension: choosing a
/// value replaces the dimension's selection, choosing it again (or the "All"
/// option) clears it.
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

/// Human label for a trainer loading mode.
pub fn loading_mode_label(mode: Option<&str>) -> &'static str {
    match mode {
        Some("source_directory") => "Run from current directory",
        Some("copy_to_prefix") => "Copy into prefix",
        _ => "Unknown",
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

/// Fixed facet order for loading modes.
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
    /// Stable list key (`{tap_url}::{relative_path}`).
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
