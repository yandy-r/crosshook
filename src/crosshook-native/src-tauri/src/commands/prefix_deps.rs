//! Thin IPC adapters over the prefix-dependency service.
//!
//! The service owns tool selection, the per-prefix job key, the supervised
//! install child, the Windows-version restore journal and its recovery. An
//! install's events are relayed by `crate::event_bridge` with the raw request
//! `profile_name`/`prefix_path` (listeners match on the exact strings they sent).

use crosshook_app::ipc::process::prefix_deps::DepInstallStarted;
use crosshook_app::services::prefix_deps::PrefixVersionRepairStatus;
use crosshook_core::prefix_deps::{BinaryDetectionResult, PrefixDependencyStatus};
use tauri::AppHandle;

use super::{AppState, IpcResult};
use crate::error_map::ipc;
use crate::event_bridge::relay_prefix_deps;

#[tauri::command]
pub async fn detect_protontricks_binary(app: AppState<'_>) -> IpcResult<BinaryDetectionResult> {
    ipc(app.services().prefix_deps.detect_binary().await)
}

/// Check which prefix dependencies are installed for a profile.
#[tauri::command]
pub async fn check_prefix_dependencies(
    profile_name: String,
    prefix_path: String,
    packages: Vec<String>,
    app: AppState<'_>,
) -> IpcResult<Vec<PrefixDependencyStatus>> {
    ipc(app
        .services()
        .prefix_deps
        .check(profile_name, prefix_path, packages)
        .await)
}

/// Start installing prefix dependencies; progress streams on `prefix-dep-log`,
/// then `prefix-dep-complete`.
#[tauri::command]
pub async fn install_prefix_dependency(
    profile_name: String,
    prefix_path: String,
    packages: Vec<String>,
    handle: AppHandle,
    app: AppState<'_>,
) -> IpcResult<DepInstallStarted> {
    let run = ipc(app
        .services()
        .prefix_deps
        .start_install(profile_name.clone(), prefix_path.clone(), packages)
        .await)?;
    let job_id = run.run_id().to_owned();
    relay_prefix_deps(handle, profile_name, prefix_path, run);
    Ok(DepInstallStarted { job_id })
}

/// Return whether a prefix has an interrupted or failed Windows-version restore.
/// The status is per prefix; `profile_name` only decides which Proton build
/// `repair_proton` names for a repair from that profile.
#[tauri::command]
pub async fn get_prefix_version_repair_status(
    profile_name: String,
    prefix_path: String,
    app: AppState<'_>,
) -> IpcResult<PrefixVersionRepairStatus> {
    ipc(app
        .services()
        .prefix_deps
        .repair_status_for(prefix_path, Some(profile_name))
        .await)
}

/// Retry and verify a persisted Windows-version restore plan. The repair is
/// per prefix; a winetricks row whose own Proton builds are gone runs with the
/// Proton of `profile_name` when that profile uses the prefix.
#[tauri::command]
pub async fn repair_prefix_windows_version(
    profile_name: String,
    prefix_path: String,
    app: AppState<'_>,
) -> IpcResult<PrefixVersionRepairStatus> {
    ipc(app
        .services()
        .prefix_deps
        .repair_for(prefix_path, Some(profile_name))
        .await)
}

#[tauri::command]
pub async fn get_dependency_status(
    profile_name: String,
    prefix_path: String,
    app: AppState<'_>,
) -> IpcResult<Vec<PrefixDependencyStatus>> {
    ipc(app
        .services()
        .prefix_deps
        .dependency_status(profile_name, prefix_path)
        .await)
}
