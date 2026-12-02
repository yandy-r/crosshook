//! Installing a community-recommended version: the provider is resolved from
//! the catalogs, then the install runs through the legacy entry point so the
//! offline gate, install-root authorization and job supervision stay in one
//! place.

use crosshook_core::protonup::providers::describe_providers;
use crosshook_core::protonup::{ProtonUpInstallRequest, ProtonUpInstallResult};

use super::{ProtonUpService, DEFAULT_PROVIDER_ID};
use crate::AppError;

impl ProtonUpService {
    /// Installs `version` (for example a suggestion's `recommended_version`)
    /// into the default trusted install root through
    /// [`install_version`](Self::install_version).
    ///
    /// The provider is the first one, in registry order, whose catalog lists
    /// the trimmed version exactly; catalogs are read cache-first with the
    /// `protonup_include_prereleases` setting and never force-refreshed. A
    /// version no catalog lists installs through [`DEFAULT_PROVIDER_ID`].
    /// Nothing is read when the install cannot start (offline mode or
    /// unreadable settings): the refusal still comes from `install_version`.
    ///
    /// # Errors
    /// Task failures, as [`install_version`](Self::install_version).
    pub async fn install_recommended(
        &self,
        version: String,
    ) -> Result<ProtonUpInstallResult, AppError> {
        let version = version.trim().to_string();
        let flags = self.flags().await;
        let provider = if flags.network_block().is_some() || version.is_empty() {
            DEFAULT_PROVIDER_ID.to_string()
        } else {
            self.provider_for_version(&version, flags.include_prereleases)
                .await
        };
        self.install_version(ProtonUpInstallRequest {
            provider,
            version,
            target_root: String::new(),
            force: false,
        })
        .await
    }

    /// The first provider, in registry order, whose catalog lists `version`;
    /// [`DEFAULT_PROVIDER_ID`] when none does.
    async fn provider_for_version(&self, version: &str, include_prereleases: bool) -> String {
        for provider in describe_providers() {
            let catalog = self
                .catalog
                .versions(&provider.id, false, include_prereleases)
                .await;
            if catalog
                .versions
                .iter()
                .any(|entry| entry.version == version)
            {
                return provider.id;
            }
        }
        DEFAULT_PROVIDER_ID.to_string()
    }
}
