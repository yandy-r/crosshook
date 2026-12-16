//! Community profile index operations.
//!
//! This module handles indexing of community tap profiles and trainer sources
//! into the metadata database. It enforces A6 string length bounds and validates
//! trainer source URLs (HTTPS-only).

mod catalog;
mod constants;
mod helpers;
mod indexing;
mod queries;
mod trainer_sources;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod trainer_reindex_tests;

// Re-export public API (preserving existing import paths)
pub(super) use catalog::query_subscribed_catalog;
pub use catalog::{
    degraded_catalog_from_taps, degraded_catalog_from_workspaces, query_community_catalog,
};
pub(super) use helpers::tap_identity;
pub use indexing::index_community_tap_result_with_trainers;
pub use queries::list_community_tap_profiles;

// Re-export parent types for internal use
use super::{db, MetadataStoreError};
