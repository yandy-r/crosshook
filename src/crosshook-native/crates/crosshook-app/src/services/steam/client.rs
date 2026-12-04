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

/// Finds manifest search roots for a profile, starting with its compatdata
/// library and supplementing it with roots from the resolved Steam client.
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
    let client_roots = discover_steam_root_candidates(primary, diagnostics);
    let library_root = steam_library_root_from_compatdata(compatdata_path);
    let library_root = Path::new(&library_root);
    if library_root == primary {
        return client_roots;
    }

    let has_profile_library =
        !library_root.as_os_str().is_empty() && library_root.join("steamapps").is_dir();
    let profile_roots = discover_steam_root_candidates(library_root, diagnostics);
    let (mut roots, fallback) = if has_profile_library {
        (profile_roots, client_roots)
    } else {
        // Profile discovery fell back to standard roots. Keep the selected
        // client ahead of those when the profile's library is unavailable.
        (client_roots, profile_roots)
    };
    for root in fallback {
        if !roots.contains(&root) {
            roots.push(root);
        }
    }
    roots
}
