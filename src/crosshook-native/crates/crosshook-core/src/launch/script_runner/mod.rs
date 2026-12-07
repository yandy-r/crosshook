mod common;
mod native;
mod proton_game;
mod proton_resolution;
mod proton_trainer;
mod steam_helpers;
mod trainer_staging;
mod trainer_staging_host;
mod umu;

#[cfg(test)]
mod tests;

pub use common::gamescope_pid_capture_path;
pub use native::build_native_game_command;
pub use proton_game::build_proton_game_command;
pub use proton_trainer::{
    build_proton_trainer_command, build_steam_trainer_command, steam_trainer_request,
};
pub use steam_helpers::build_helper_command;
pub(crate) use steam_helpers::steam_helper_mangohud_read_cfg_gamescope;

#[cfg(test)]
pub(crate) use proton_game::build_proton_game_command_inner;
pub(crate) use proton_resolution::resolve_launch_proton_path;
#[cfg(test)]
pub(crate) use proton_trainer::build_proton_trainer_command_inner;
pub(crate) use umu::{
    auto_direct_proton_steam_app_id, force_no_umu_for_launch_request,
    point_umu_wineprefix_at_compat_data, proton_path_dirname, resolve_steam_app_id_for_umu,
    resolved_umu_game_id_for_env, resolved_umu_store_for_env, should_use_umu,
};
