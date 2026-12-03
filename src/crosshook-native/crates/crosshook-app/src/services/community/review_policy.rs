//! Fields surfaced in the native Community wizard before a profile is saved.

use crosshook_core::launch::{METHOD_NATIVE, METHOD_PROTON_RUN, METHOD_STEAM_APPLAUNCH};
use crosshook_core::profile::{
    resolve_launch_method, GameProfile, GameSection, RuntimeSection, SteamSection,
};

/// Project a source or edited draft onto the fields the Community wizard exposes.
/// Build from defaults so a new profile field requires an explicit opt-in here.
pub fn reviewed_import_draft(source: &GameProfile) -> GameProfile {
    let mut profile = GameProfile {
        game: GameSection {
            name: source.game.name.clone(),
            executable_path: source.game.executable_path.clone(),
            ..GameSection::default()
        },
        ..GameProfile::default()
    };
    profile.trainer.community_trainer_sha256 =
        source.trainer.community_trainer_sha256.trim().to_owned();

    let method = resolve_launch_method(source);
    if source.launch.method.trim() == method {
        profile.launch.method = method.to_owned();
    }
    if method == METHOD_STEAM_APPLAUNCH {
        profile.steam = SteamSection {
            enabled: true,
            app_id: source.steam.app_id.clone(),
            compatdata_path: source.steam.compatdata_path.clone(),
            proton_path: source.steam.proton_path.clone(),
            ..SteamSection::default()
        };
    }
    if method == METHOD_PROTON_RUN {
        profile.runtime = RuntimeSection {
            prefix_path: source.runtime.prefix_path.clone(),
            proton_path: source.runtime.proton_path.clone(),
            steam_app_id: source.runtime.steam_app_id.clone(),
            umu_store: source.runtime.umu_store.clone(),
            umu_codename: source.runtime.umu_codename.clone(),
            umu_preference: source.runtime.umu_preference,
            ..RuntimeSection::default()
        };
    }
    if method != METHOD_NATIVE {
        profile
            .steam
            .launcher
            .display_name
            .clone_from(&source.steam.launcher.display_name);
        profile.trainer.path.clone_from(&source.trainer.path);
        profile
            .trainer
            .trainer_type
            .clone_from(&source.trainer.trainer_type);
        profile.trainer.loading_mode = source.trainer.loading_mode;
        profile
            .trainer
            .required_protontricks
            .clone_from(&source.trainer.required_protontricks);
    }
    profile
}

/// Static labels for differences, without showing values from discarded fields.
pub(super) fn reset_settings(source: &GameProfile, approved: &GameProfile) -> Vec<&'static str> {
    let mut settings = Vec::new();
    let mut known = source.clone();
    known.clear_extra();
    let mut add = |changed, label| {
        if changed {
            settings.push(label);
        }
    };
    add(&known != source, "Unrecognized profile fields");
    let source = &known;
    let launch = &source.launch;
    let allowed = &approved.launch;
    add(
        launch.custom_env_vars != allowed.custom_env_vars,
        "Custom launch environment",
    );
    add(
        launch.gamescope != allowed.gamescope,
        "Game Gamescope settings",
    );
    add(
        launch.trainer_gamescope != allowed.trainer_gamescope,
        "Trainer Gamescope settings",
    );
    add(launch.mangohud != allowed.mangohud, "MangoHud settings");
    add(
        launch.optimizations != allowed.optimizations
            || launch.presets != allowed.presets
            || launch.active_preset != allowed.active_preset,
        "Launch optimizations and presets",
    );
    add(
        launch.command_arguments != allowed.command_arguments,
        "Launch arguments",
    );
    add(
        launch.network_isolation != allowed.network_isolation,
        "Trainer network isolation",
    );
    add(
        launch.method.trim() != allowed.method,
        "Unrecognized launch method",
    );
    add(
        source.runtime.working_directory != approved.runtime.working_directory,
        "Working directory",
    );
    add(
        source.runtime.umu_game_id != approved.runtime.umu_game_id,
        "Custom umu game ID",
    );
    add(
        source.pre_launch_hooks != approved.pre_launch_hooks
            || source.post_exit_hooks != approved.post_exit_hooks,
        "Pre-launch and post-exit hooks",
    );
    add(
        source.injection != approved.injection,
        "DLL injection settings",
    );
    add(
        source.local_override != approved.local_override,
        "Local overrides",
    );
    add(
        source.game != approved.game
            || source.steam.launcher.icon_path != approved.steam.launcher.icon_path,
        "Artwork and launcher icon",
    );
    let mut runtime = source.runtime.clone();
    runtime.working_directory.clear();
    runtime.umu_game_id.clear();
    let mut steam = source.steam.clone();
    steam.launcher.icon_path.clear();
    steam.enabled = approved.steam.enabled;
    add(
        runtime != approved.runtime || steam != approved.steam,
        "Inactive runner settings",
    );
    add(
        source.trainer != approved.trainer,
        "Unreviewed trainer settings",
    );
    settings
}
