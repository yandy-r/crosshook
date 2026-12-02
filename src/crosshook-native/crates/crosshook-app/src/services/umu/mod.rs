//! umu database refresh, CSV coverage and GAMEID cache operations.

mod coverage;
mod refresh;
mod seams;

use std::sync::Arc;

use crosshook_core::metadata::MetadataStore;
use crosshook_core::settings::SettingsStore;
use tokio::sync::Mutex;

use seams::{CoreUmuRefresher, UmuRefresher};

/// Toolkit-independent umu database operations over the shared metadata store.
#[derive(Clone)]
pub struct UmuService {
    metadata: MetadataStore,
    refresher: Arc<dyn UmuRefresher>,
    refreshing: Arc<Mutex<()>>,
    settings: Option<SettingsStore>,
}

impl UmuService {
    /// Builds the service with the production umu database refresher.
    pub fn new(metadata: MetadataStore, settings: SettingsStore) -> Self {
        Self {
            metadata,
            refresher: Arc::new(CoreUmuRefresher),
            refreshing: Arc::default(),
            settings: Some(settings),
        }
    }

    #[cfg(test)]
    pub(crate) fn with_refresher(
        metadata: MetadataStore,
        refresher: Arc<dyn UmuRefresher>,
    ) -> Self {
        Self {
            metadata,
            refresher,
            refreshing: Arc::default(),
            settings: None,
        }
    }
}

static_assertions::assert_impl_all!(UmuService: Send, Sync);

#[cfg(test)]
mod tests;
