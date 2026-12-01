use crosshook_core::launch::LaunchRequest;
use crosshook_core::profile::GameProfile;
use crosshook_core::settings::UmuPreference;

use crate::commands::{AppState, IpcResult};
use crate::error_map::ipc;

#[tauri::command(async)]
pub async fn build_launch_request(
    profile_name: Option<String>,
    draft: Option<GameProfile>,
    method_override: Option<String>,
    steam_client_install_path: Option<String>,
    umu_default: Option<UmuPreference>,
    app: AppState<'_>,
) -> IpcResult<Option<LaunchRequest>> {
    ipc(app
        .services()
        .launch
        .build_launch_request(
            profile_name,
            draft,
            method_override,
            steam_client_install_path,
            umu_default,
        )
        .await)
}
