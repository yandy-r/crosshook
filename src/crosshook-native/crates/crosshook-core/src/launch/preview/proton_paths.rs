//! The Proton paths a launch runs with, resolved by the builders' own helpers,
//! so the preview's environment, `proton_setup` and command agree.

use std::collections::BTreeMap;
use std::path::Path;

use super::types::ProtonSetup;
use crate::launch::request::LaunchRequest;
use crate::launch::runtime_helpers::merge_runtime_proton_into_map;
use crate::launch::script_runner::{
    point_umu_wineprefix_at_compat_data, resolve_launch_proton_path, should_use_umu,
};
use crate::platform::normalize_flatpak_host_path;

/// What the builder for a Proton launch passes as `WINEPREFIX`,
/// `STEAM_COMPAT_DATA_PATH` and `STEAM_COMPAT_CLIENT_INSTALL_PATH`, and the
/// program it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ResolvedProtonPaths {
    pub wine_prefix: String,
    pub compat_data: String,
    /// `None` when the builder sets no `STEAM_COMPAT_CLIENT_INSTALL_PATH`.
    pub steam_client_install_path: Option<String>,
    /// The Proton the builder resolves (under Flatpak a matching user-local
    /// compat tool replaces the configured one).
    pub proton_executable: String,
    /// `Some` when the launch runs through `umu-run`.
    pub umu_run_path: Option<String>,
}

impl ResolvedProtonPaths {
    /// The `proton_run` paths of the game and trainer builders: the prefix
    /// from its Flatpak-normalized host path and, on umu-run, `WINEPREFIX`
    /// pointed at the compat-data directory.
    pub(super) fn for_proton_run(request: &LaunchRequest, force_no_umu: bool) -> Self {
        let steam_client = request.steam.steam_client_install_path.trim();
        let mut env = BTreeMap::new();
        merge_runtime_proton_into_map(&mut env, request.runtime.prefix_path.trim(), steam_client);
        let (use_umu, umu_run_path) = should_use_umu(request, force_no_umu);
        if use_umu {
            point_umu_wineprefix_at_compat_data(&mut env);
        }
        let mut take = |key: &str| env.remove(key);
        Self {
            wine_prefix: take("WINEPREFIX").unwrap_or_default(),
            compat_data: take("STEAM_COMPAT_DATA_PATH").unwrap_or_default(),
            steam_client_install_path: take("STEAM_COMPAT_CLIENT_INSTALL_PATH"),
            proton_executable: resolve_launch_proton_path(
                request.runtime.proton_path.trim(),
                steam_client,
            ),
            umu_run_path: umu_run_path.filter(|_| use_umu),
        }
    }

    /// The `steam_applaunch` game paths of the Steam helper: the compatdata
    /// and Steam client from their Flatpak-normalized host paths, and
    /// `<compatdata>/pfx` as the prefix. Steam launches never use umu.
    pub(super) fn for_steam_applaunch(request: &LaunchRequest) -> Self {
        let compat_data = normalize_flatpak_host_path(&request.steam.compatdata_path)
            .trim()
            .to_string();
        let steam_client = normalize_flatpak_host_path(&request.steam.steam_client_install_path)
            .trim()
            .to_string();
        Self {
            wine_prefix: Path::new(&compat_data)
                .join("pfx")
                .to_string_lossy()
                .into_owned(),
            proton_executable: resolve_launch_proton_path(
                request.steam.proton_path.trim(),
                request.steam.steam_client_install_path.trim(),
            ),
            compat_data,
            steam_client_install_path: Some(steam_client),
            umu_run_path: None,
        }
    }

    pub(super) fn to_proton_setup(&self) -> ProtonSetup {
        ProtonSetup {
            wine_prefix_path: self.wine_prefix.clone(),
            compat_data_path: self.compat_data.clone(),
            steam_client_install_path: self.steam_client_install_path.clone().unwrap_or_default(),
            proton_executable: self.proton_executable.clone(),
            umu_run_path: self.umu_run_path.clone(),
        }
    }
}
