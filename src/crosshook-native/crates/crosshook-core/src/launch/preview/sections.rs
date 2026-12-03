use std::path::Path;

use super::types::{PreviewTrainerInfo, ProtonSetup};
use crate::launch::request::{
    LaunchRequest, METHOD_NATIVE, METHOD_PROTON_RUN, METHOD_STEAM_APPLAUNCH,
};
use crate::launch::runtime_helpers::{
    resolve_effective_working_directory, resolve_proton_paths, resolve_steam_client_install_path,
};
use crate::launch::script_runner::should_use_umu;
use crate::launch::trainer_paths::build_staged_trainer_path;
use crate::platform::normalize_flatpak_host_path;
use crate::profile::TrainerLoadingMode;

/// Builds Proton setup details. Returns `None` for native method.
/// `force_no_umu` mirrors the builders' umu opt-out for this request.
pub(super) fn build_proton_setup(
    request: &LaunchRequest,
    method: &str,
    force_no_umu: bool,
) -> Option<ProtonSetup> {
    match method {
        METHOD_PROTON_RUN => {
            let resolved_paths =
                resolve_proton_paths(Path::new(request.runtime.prefix_path.trim()));

            let steam_client =
                resolve_steam_client_install_path(request.steam.steam_client_install_path.trim())
                    .unwrap_or_default();

            let (use_umu, umu_run_path) = should_use_umu(request, force_no_umu);
            let umu_run_path_field = if use_umu { umu_run_path } else { None };

            Some(ProtonSetup {
                wine_prefix_path: resolved_paths
                    .wine_prefix_path
                    .to_string_lossy()
                    .into_owned(),
                compat_data_path: resolved_paths
                    .compat_data_path
                    .to_string_lossy()
                    .into_owned(),
                steam_client_install_path: steam_client,
                proton_executable: request.runtime.proton_path.trim().to_string(),
                umu_run_path: umu_run_path_field,
            })
        }
        METHOD_STEAM_APPLAUNCH => {
            // Steam opt-out: never reflect umu in the preview setup.
            let compatdata = request.steam.compatdata_path.trim();

            Some(ProtonSetup {
                wine_prefix_path: Path::new(compatdata)
                    .join("pfx")
                    .to_string_lossy()
                    .into_owned(),
                compat_data_path: compatdata.to_string(),
                steam_client_install_path: request
                    .steam
                    .steam_client_install_path
                    .trim()
                    .to_string(),
                proton_executable: request.steam.proton_path.trim().to_string(),
                umu_run_path: None,
            })
        }
        _ => None,
    }
}

/// Builds trainer info. Returns `None` if trainer path is empty or native method.
///
/// For `copy_to_prefix` mode, computes the staged path via string manipulation
/// without calling `stage_trainer_into_prefix()` (which has side effects).
pub(super) fn build_trainer_info(
    request: &LaunchRequest,
    method: &str,
) -> Option<PreviewTrainerInfo> {
    if method == METHOD_NATIVE {
        return None;
    }

    let trainer_path = request.trainer_path.trim();
    if trainer_path.is_empty() {
        return None;
    }

    let host_path = request.trainer_host_path.trim().to_string();
    let loading_mode = request.trainer_loading_mode;

    let staged_path = if request.trainer_loading_mode == TrainerLoadingMode::CopyToPrefix {
        build_staged_trainer_path(request.trainer_host_path.as_str())
    } else {
        None
    };

    Some(PreviewTrainerInfo {
        path: trainer_path.to_string(),
        host_path,
        loading_mode,
        staged_path,
    })
}

/// Resolves the working directory shown in preview output, as the builders
/// do: the configured directory, else the directory of the game or, for a
/// trainer-only launch, of the trainer.
///
/// A `steam_applaunch` game intentionally reports no working directory
/// because Steam starts it; a Steam trainer is previewed as its `proton_run`
/// twin, which has one.
pub(super) fn resolve_working_directory(request: &LaunchRequest, method: &str) -> String {
    if method == METHOD_STEAM_APPLAUNCH {
        return String::new();
    }

    let primary_path = if request.launch_trainer_only {
        &request.trainer_host_path
    } else {
        &request.game_path
    };
    resolve_effective_working_directory(
        normalize_flatpak_host_path(&request.runtime.working_directory).trim(),
        Path::new(normalize_flatpak_host_path(primary_path).trim()),
    )
    .unwrap_or_default()
}
