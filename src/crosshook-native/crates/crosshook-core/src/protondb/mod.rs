//! ProtonDB lookup contract and normalized advisory models.

mod aggregation;
mod client;
mod fetch;
pub mod models;
pub mod suggestions;

pub use aggregation::{is_reserved_env_key, BLOCKED_ENV_KEY_PREFIXES, RESERVED_ENV_KEYS};
pub use client::lookup_protondb_with_endpoints;
pub use fetch::ProtonDbEndpoints;
pub use models::{
    cache_key_for_app_id, normalize_app_id, ProtonDbAdvisoryKind, ProtonDbAdvisoryNote,
    ProtonDbCacheState, ProtonDbEnvVarSuggestion, ProtonDbLaunchOptionSuggestion,
    ProtonDbLookupResult, ProtonDbLookupState, ProtonDbRecommendationGroup, ProtonDbSnapshot,
    ProtonDbTier, PROTONDB_CACHE_NAMESPACE,
};
pub use suggestions::{
    derive_suggestions, validate_env_suggestion, AcceptSuggestionRequest, AcceptSuggestionResult,
    CatalogSuggestionItem, EnvVarSuggestionItem, LaunchOptionSuggestionItem, ProtonDbSuggestionSet,
    SuggestionStatus,
};

#[cfg(test)]
mod tests;

#[cfg(test)]
mod fetch_tests;

#[cfg(test)]
mod cache_tests;
