//! Discovery intents (input), effects (service calls as data) and notices.

use super::{CatalogPage, CatalogQuery, ExternalResponse, ExternalSource, FacetKey};
use crate::ServiceError;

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
