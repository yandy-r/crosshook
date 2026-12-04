use crosshook_core::steam::{
    discover_compat_tools, discover_steam_root_candidates, resolve_steam_client_install_path,
    ProtonInstall,
};

use super::SteamService;
use crate::services::run_blocking;
use crate::AppError;

impl SteamService {
    /// Performs fresh Proton discovery on the blocking pool on every call.
    pub async fn list_proton_installs(
        &self,
        steam_client_install_path: Option<String>,
    ) -> Result<Vec<ProtonInstall>, AppError> {
        run_blocking(move || {
            let configured_path = steam_client_install_path.as_deref().unwrap_or_default();
            let discovery_path = if configured_path.is_empty() {
                resolve_steam_client_install_path("", "")
            } else {
                // Callers may deliberately select a library-only root that
                // contains compatibility tools but no full Steam client.
                std::path::PathBuf::from(configured_path)
            };
            let mut diagnostics = Vec::new();
            let roots = discover_steam_root_candidates(discovery_path, &mut diagnostics);
            let installs = discover_compat_tools(&roots, &mut diagnostics);
            for entry in &diagnostics {
                tracing::debug!(entry, "proton discovery diagnostic");
            }
            Ok(installs)
        })
        .await
    }
}
