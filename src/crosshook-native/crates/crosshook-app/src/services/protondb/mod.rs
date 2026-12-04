//! Toolkit-independent ProtonDB lookup and suggestion operations.

use crosshook_core::metadata::MetadataStore;
use crosshook_core::profile::ProfileStore;
use crosshook_core::protondb::ProtonDbEndpoints;

mod lookup;
mod suggestions;
#[cfg(test)]
mod tests;

/// Number of days a dismissed suggestion is retained.
const SUGGESTION_DISMISSAL_RETENTION_DAYS: u32 = 30;

/// ProtonDB operations over the application's existing metadata and profiles.
#[derive(Clone)]
pub struct ProtonDbService {
    metadata: MetadataStore,
    profiles: ProfileStore,
    endpoints: ProtonDbEndpoints,
}

impl ProtonDbService {
    /// Creates a service using the application's existing stores.
    pub fn new(metadata: MetadataStore, profiles: ProfileStore) -> Self {
        Self {
            metadata,
            profiles,
            endpoints: ProtonDbEndpoints::default(),
        }
    }

    /// Points live lookups at `endpoints`; they still pass core's ProtonDB
    /// URL rule, so a loopback origin is refused before any request; tests use
    /// that to force a failed lookup.
    #[cfg(test)]
    pub(crate) fn with_endpoints(mut self, endpoints: ProtonDbEndpoints) -> Self {
        self.endpoints = endpoints;
        self
    }
}

static_assertions::assert_impl_all!(ProtonDbService: Send, Sync);
