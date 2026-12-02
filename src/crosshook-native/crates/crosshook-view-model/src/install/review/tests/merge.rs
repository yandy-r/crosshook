//! `merge_install_game_result_into_draft` against Classic
//! `mergeInstallGameResultIntoDraft.ts`, over real `GameProfile` values.

use crosshook_core::profile::{GameProfile, InjectionStage, LaunchSection, LocalOverrideSection};

use super::super::{apply_review_draft, merge_install_game_result_into_draft, review_draft};

/// The user's draft before the install: tuned launch, injection and local
/// overrides, an edited identity and art, and an old trainer.
fn current() -> GameProfile {
    let mut profile = GameProfile::default();
    profile.game.name = "My Edited Name".to_owned();
    profile.game.executable_path = "/old/exe".to_owned();
    profile.game.custom_cover_art_path = "/art/cover.png".to_owned();
    profile.game.custom_portrait_art_path = "/art/portrait.png".to_owned();
    profile.game.custom_background_art_path = "/art/background.png".to_owned();
    profile.trainer.path = "/old/trainer.exe".to_owned();
    profile.trainer.trainer_type = "old-type".to_owned();
    profile.trainer.required_protontricks = vec!["dotnet48".to_owned()];
    profile.launch = LaunchSection {
        method: "proton_run".to_owned(),
        active_preset: "my-preset".to_owned(),
        ..LaunchSection::default()
    };
    profile
        .launch
        .custom_env_vars
        .insert("MY_VAR".to_owned(), "1".to_owned());
    profile.injection.stage = InjectionStage::Manual;
    profile.local_override = LocalOverrideSection {
        runtime: crosshook_core::profile::LocalOverrideRuntimeSection {
            prefix_path: "/override/prefix".to_owned(),
            ..Default::default()
        },
        ..LocalOverrideSection::default()
    };
    profile.steam.app_id = "111".to_owned();
    profile.runtime.prefix_path = "/old/prefix".to_owned();
    profile
}

/// What the installer produced: the authoritative install fields.
fn next() -> GameProfile {
    let mut profile = GameProfile::default();
    profile.game.name = "Installed Name".to_owned();
    profile.game.executable_path = "/new/exe".to_owned();
    profile.game.custom_cover_art_path = "/installed/cover.png".to_owned();
    profile.game.custom_portrait_art_path = "/installed/portrait.png".to_owned();
    profile.game.custom_background_art_path = "/installed/background.png".to_owned();
    profile.trainer.path = "/new/trainer.exe".to_owned();
    profile.trainer.trainer_type = "new-type".to_owned();
    profile.launch = LaunchSection {
        method: "steam_applaunch".to_owned(),
        ..LaunchSection::default()
    };
    profile.injection.stage = InjectionStage::GameProcessReady;
    profile.steam.app_id = "222".to_owned();
    profile.runtime.prefix_path = "/new/prefix".to_owned();
    profile.runtime.proton_path = "/new/proton".to_owned();
    profile.runtime.working_directory = "/new".to_owned();
    profile
}

#[test]
fn next_is_taken_wholesale_except_launch_injection_and_local_overrides() {
    let (current, next) = (current(), next());
    let merged = merge_install_game_result_into_draft(&current, &next);
    // Kept from the draft.
    assert_eq!(merged.launch, current.launch);
    assert_eq!(merged.launch.method, "proton_run");
    assert_eq!(merged.launch.active_preset, "my-preset");
    assert_eq!(
        merged.launch.custom_env_vars.get("MY_VAR"),
        Some(&"1".to_owned())
    );
    assert_eq!(merged.injection, current.injection);
    assert_eq!(merged.injection.stage, InjectionStage::Manual);
    assert_eq!(merged.local_override, current.local_override);
    // Everything else from the install.
    assert_eq!(merged.steam, next.steam);
    assert_eq!(merged.runtime, next.runtime);
    assert_eq!(merged.runtime.prefix_path, "/new/prefix");
    assert_eq!(merged.pre_launch_hooks, next.pre_launch_hooks);
    assert_eq!(merged.post_exit_hooks, next.post_exit_hooks);
    assert_eq!(merged.extra, next.extra);
    // The inputs are untouched.
    assert_eq!(current.game.name, "My Edited Name");
    assert_eq!(next.launch.method, "steam_applaunch");
}

#[test]
fn a_non_blank_current_game_name_and_custom_art_win() {
    let merged = merge_install_game_result_into_draft(&current(), &next());
    assert_eq!(merged.game.name, "My Edited Name");
    // The executable is the install's.
    assert_eq!(merged.game.executable_path, "/new/exe");
    assert_eq!(merged.game.custom_cover_art_path, "/art/cover.png");
    assert_eq!(merged.game.custom_portrait_art_path, "/art/portrait.png");
    assert_eq!(
        merged.game.custom_background_art_path,
        "/art/background.png"
    );
}

#[test]
fn a_blank_current_game_name_or_art_field_takes_the_installs() {
    let mut current = current();
    current.game.name = "   ".to_owned();
    current.game.custom_portrait_art_path.clear();
    let next = next();
    let merged = merge_install_game_result_into_draft(&current, &next);
    assert_eq!(merged.game.name, "Installed Name");
    // Per field: the blank one is replaced, the others are kept.
    assert_eq!(merged.game.custom_cover_art_path, "/art/cover.png");
    assert_eq!(
        merged.game.custom_portrait_art_path,
        "/installed/portrait.png"
    );
    assert_eq!(
        merged.game.custom_background_art_path,
        "/art/background.png"
    );

    // An empty draft loses every art field to the install.
    let merged = merge_install_game_result_into_draft(&GameProfile::default(), &next);
    assert_eq!(merged.game.name, "Installed Name");
    assert_eq!(merged.game.custom_cover_art_path, "/installed/cover.png");
    assert_eq!(
        merged.game.custom_portrait_art_path,
        "/installed/portrait.png"
    );
    assert_eq!(
        merged.game.custom_background_art_path,
        "/installed/background.png"
    );
}

#[test]
fn the_trainer_section_is_the_drafts_with_the_installs_path_when_set() {
    let merged = merge_install_game_result_into_draft(&current(), &next());
    assert_eq!(merged.trainer.path, "/new/trainer.exe");
    assert_eq!(merged.trainer.trainer_type, "old-type");
    assert_eq!(
        merged.trainer.required_protontricks,
        vec!["dotnet48".to_owned()]
    );

    // A blank install trainer path keeps the draft's.
    let mut next = next();
    next.trainer.path = "  ".to_owned();
    let merged = merge_install_game_result_into_draft(&current(), &next);
    assert_eq!(merged.trainer.path, "/old/trainer.exe");
    assert_eq!(merged.trainer.trainer_type, "old-type");
}

#[test]
fn the_review_draft_reads_and_writes_the_two_review_fields() {
    let next = next();
    let draft = review_draft(&next);
    assert_eq!(draft.executable_path, "/new/exe");
    assert_eq!(draft.working_directory, "/new");

    let mut edited = draft.clone();
    edited.set_executable_path("/pfx/drive_c/Game/Game.exe");
    let applied = apply_review_draft(&next, &edited);
    assert_eq!(applied.game.executable_path, "/pfx/drive_c/Game/Game.exe");
    assert_eq!(applied.runtime.working_directory, "/pfx/drive_c/Game");
    // Nothing else changes.
    assert_eq!(applied.game.name, next.game.name);
    assert_eq!(applied.steam, next.steam);
    assert_eq!(applied.launch, next.launch);
    assert_eq!(applied.trainer, next.trainer);
    assert_eq!(
        next.game.executable_path, "/new/exe",
        "the input is untouched"
    );
}

#[test]
fn the_merge_never_moves_the_machine_local_paths_into_the_base() {
    // The draft's local overrides stay local: the base runtime comes from
    // the install, the override section from the draft.
    let merged = merge_install_game_result_into_draft(&current(), &next());
    assert_eq!(
        merged.local_override.runtime.prefix_path,
        "/override/prefix"
    );
    assert_eq!(merged.runtime.prefix_path, "/new/prefix");
    let effective = merged.effective_profile();
    assert_eq!(effective.runtime.prefix_path, "/override/prefix");
}
