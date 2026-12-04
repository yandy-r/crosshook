use std::path::Path;

use super::types::PreviewTrainerInfo;
use crate::launch::env::WINE_ENV_VARS_TO_CLEAR;
use crate::launch::request::{
    LaunchRequest, METHOD_NATIVE, METHOD_PROTON_RUN, METHOD_STEAM_APPLAUNCH,
};
use crate::launch::runtime_helpers::resolve_effective_working_directory;
use crate::launch::trainer_paths::build_staged_trainer_path;
use crate::platform::normalize_flatpak_host_path;
use crate::profile::TrainerLoadingMode;

/// The inherited variables the launch builder removes from the launched
/// process, in [`WINE_ENV_VARS_TO_CLEAR`] order.
///
/// Only the trainer builder (a `proton_run` trainer, and a Steam trainer
/// through its `proton_run` twin) removes any: every listed variable the
/// command does not set itself (`set_keys`: the builder's environment and the
/// profile's custom variables). It does so only outside Flatpak; inside, the
/// host process starts from `flatpak-spawn --clear-env`, so nothing is
/// inherited and nothing is removed. Game and native builders remove nothing.
pub(super) fn build_cleared_variables<'a>(
    request: &'a LaunchRequest,
    method: &str,
    set_keys: impl IntoIterator<Item = &'a str>,
    flatpak: bool,
) -> Vec<String> {
    if flatpak || !request.launch_trainer_only || method != METHOD_PROTON_RUN {
        return Vec::new();
    }
    let set_keys: Vec<&str> = set_keys
        .into_iter()
        .chain(request.custom_env_vars.keys().map(String::as_str))
        .collect();
    WINE_ENV_VARS_TO_CLEAR
        .iter()
        .filter(|key| !set_keys.contains(key))
        .map(|key| (*key).to_string())
        .collect()
}

/// Builds trainer info. Returns `None` if trainer path is empty or native method.
///
/// For `copy_to_prefix` mode, computes the staged path via string manipulation
/// without calling `stage_trainer_into_prefix_with()` (which has side effects).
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
