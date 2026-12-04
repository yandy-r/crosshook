use crosshook_core::steam::{
    attempt_auto_populate, discover_steam_root_candidates, resolve_steam_client_install_path,
    steam_library_root_from_compatdata, SteamAutoPopulateRequest, SteamAutoPopulateResult,
};
use std::path::{Path, PathBuf};

use super::SteamService;
use crate::services::run_blocking;
use crate::AppError;

impl SteamService {
    /// Resolves the default client root without blocking the caller's executor.
    pub async fn default_client_install_path(&self) -> String {
        match run_blocking(|| {
            Ok(resolve_steam_client_install_path("", "")
                .to_string_lossy()
                .into_owned())
        })
        .await
        {
            Ok(path) => path,
            Err(error) => {
                tracing::warn!(
                    error_kind = ?error.kind(),
                    "default Steam client path resolution task failed"
                );
                String::new()
            }
        }
    }

    /// Discovers Steam fields for the supplied game without modifying a profile.
    pub async fn auto_populate(
        &self,
        request: SteamAutoPopulateRequest,
    ) -> Result<SteamAutoPopulateResult, AppError> {
        run_blocking(move || Ok(attempt_auto_populate(&request))).await
    }
}

/// Resolves the client root for a profile and retains its lexical compatdata
/// owner as a secondary Steam library root. The latter may be a library-only
/// directory rather than a complete client installation.
pub(crate) fn steam_roots_for_profile(
    compatdata_path: &str,
    configured_default: &str,
    diagnostics: &mut Vec<String>,
) -> Vec<PathBuf> {
    let resolved = resolve_steam_client_install_path(compatdata_path, configured_default);
    library_roots_for_profile(&resolved, compatdata_path, configured_default, diagnostics)
}

pub(crate) fn library_roots_for_profile(
    resolved: &Path,
    compatdata_path: &str,
    configured_default: &str,
    diagnostics: &mut Vec<String>,
) -> Vec<PathBuf> {
    // Library discovery can use an explicit library, or its ordinary default
    // roots, when no complete client is available.
    let primary = if resolved.as_os_str().is_empty() {
        Path::new(configured_default)
    } else {
        resolved
    };
    let mut roots = discover_steam_root_candidates(primary, diagnostics);

    let library_root = steam_library_root_from_compatdata(compatdata_path);
    if Path::new(&library_root) != primary {
        for root in discover_steam_root_candidates(library_root, diagnostics) {
            if !roots.contains(&root) {
                roots.push(root);
            }
        }
    }
    roots
}
