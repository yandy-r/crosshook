//! Lifecycle and launcher cleanup tests: delete and rename remove exported
//! launchers (fail-soft), rename rewrites the display name and last-used
//! setting and moves the MangoHud companion, and saves succeed with a
//! warning when metadata is disabled.

use std::collections::HashSet;
use std::fs;

use crosshook_core::profile::{GameProfile, LaunchSection};
use crosshook_core::settings::AppSettingsData;

use super::helpers::{export_launcher, home, launcher_removed, steam_profile, Harness, Metadata};
use crate::services::launcher_export::derive_launcher_name;
use crate::services::profiles::launcher_cleanup::cleanup_launchers_for_profile_delete;
use crate::services::SettingsService;
use crate::{AppEvent, ProfileChangeReason};

fn changed(reason: ProfileChangeReason, name: &str) -> AppEvent {
    AppEvent::ProfilesChanged {
        reason,
        names: vec![name.to_string()],
        origin: None,
    }
}

#[test]
fn cleanup_launchers_for_profile_delete_uses_derived_steam_paths() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().to_string_lossy().into_owned();
    let profile = steam_profile(&home);
    let info = export_launcher(&home, &profile);

    let result =
        cleanup_launchers_for_profile_delete("test-profile", &profile, &HashSet::new()).unwrap();

    assert!(result.is_some());
    assert!(launcher_removed(&info));
}

/// Regression (YAN-1684): a profile without a launcher display name exports
/// under its game name, so delete and rename cleanup must target that name
/// rather than the trainer file stem.
#[test]
fn cleanup_launchers_for_profile_delete_uses_the_export_launcher_name() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().to_string_lossy().into_owned();
    let mut profile = steam_profile(&home);
    profile.steam.launcher.display_name.clear();
    let mut exported = profile.clone();
    exported.steam.launcher.display_name = derive_launcher_name(&profile);
    let info = export_launcher(&home, &exported);

    cleanup_launchers_for_profile_delete("test-profile", &profile, &HashSet::new()).unwrap();

    assert!(
        launcher_removed(&info),
        "launcher exported as {info:?} was left on disk"
    );
}

/// Re-export by slug keeps the raw (empty) launcher name, so core names the
/// launcher after the trainer file stem; cleanup must remove that one too.
#[test]
fn cleanup_launchers_for_profile_delete_removes_the_trainer_stem_launcher() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().to_string_lossy().into_owned();
    let mut profile = steam_profile(&home);
    profile.steam.launcher.display_name.clear();
    let info = export_launcher(&home, &profile);
    assert_eq!(info.launcher_slug, "test");

    let result = cleanup_launchers_for_profile_delete("test-profile", &profile, &HashSet::new())
        .unwrap()
        .unwrap();

    assert!(result.script_deleted && result.desktop_entry_deleted);
    assert!(
        launcher_removed(&info),
        "launcher exported as {info:?} was left on disk"
    );
}

#[test]
fn cleanup_launchers_for_profile_delete_skips_native_profiles() {
    let profile = GameProfile {
        launch: LaunchSection {
            method: "native".to_string(),
            ..Default::default()
        },
        ..GameProfile::default()
    };

    let result =
        cleanup_launchers_for_profile_delete("native-profile", &profile, &HashSet::new()).unwrap();

    assert!(result.is_none());
}

#[tokio::test]
async fn delete_removes_exported_launcher_and_publishes_deleted() {
    let mut harness = Harness::new(Metadata::Enabled);
    let profile = steam_profile(&home(&harness));
    harness.profiles.save("Alpha", &profile).unwrap();
    let info = export_launcher(&home(&harness), &profile);

    harness.writer.delete("Alpha".to_string()).await.unwrap();

    assert!(!harness.profiles.profile_exists("Alpha"));
    assert!(launcher_removed(&info));
    assert_eq!(
        harness.next_event().await,
        Some(changed(ProfileChangeReason::Deleted, "Alpha"))
    );
    assert_eq!(harness.next_event().await, None);
}

#[tokio::test]
async fn delete_succeeds_when_launcher_cleanup_cannot_load_the_profile() {
    let mut harness = Harness::new(Metadata::Enabled);
    fs::create_dir_all(&harness.profiles.base_path).unwrap();
    fs::write(
        harness.profiles.base_path.join("Broken.toml"),
        "not = [valid",
    )
    .unwrap();

    harness.writer.delete("Broken".to_string()).await.unwrap();

    assert!(!harness.profiles.profile_exists("Broken"));
    assert_eq!(
        harness.next_event().await,
        Some(changed(ProfileChangeReason::Deleted, "Broken"))
    );
}

#[tokio::test]
async fn delete_clears_only_the_last_used_profile_and_a_late_save_cannot_restore_it() {
    let harness = Harness::new(Metadata::Disabled);
    for name in ["Alpha", "Beta"] {
        harness
            .profiles
            .save_without_companion(name, &GameProfile::default())
            .unwrap();
    }
    let settings =
        SettingsService::new(harness.settings.clone(), harness.profiles.base_path.clone());
    settings
        .record_last_used_profile("Alpha".into())
        .await
        .unwrap();

    harness.writer.delete("Beta".into()).await.unwrap();
    assert_eq!(harness.settings.load().unwrap().last_used_profile, "Alpha");
    harness.writer.delete("Alpha".into()).await.unwrap();
    settings
        .record_last_used_profile("Alpha".into())
        .await
        .unwrap();
    assert!(harness
        .settings
        .load()
        .unwrap()
        .last_used_profile
        .is_empty());
}

#[tokio::test]
async fn rename_cleans_launcher_and_moves_display_name_setting_and_companion() {
    let mut harness = Harness::new(Metadata::Enabled);
    let mut profile = steam_profile(&home(&harness));
    profile.launch.mangohud.enabled = true;
    harness.profiles.save("Alpha", &profile).unwrap();
    let info = export_launcher(&home(&harness), &profile);
    harness
        .settings
        .save(&AppSettingsData {
            last_used_profile: "Alpha".to_string(),
            ..AppSettingsData::default()
        })
        .unwrap();

    let had_launcher = harness
        .writer
        .rename("Alpha".to_string(), "Beta".to_string())
        .await
        .unwrap()
        .into_output();

    assert!(had_launcher);
    assert!(launcher_removed(&info));
    assert!(!harness.profiles.profile_exists("Alpha"));
    let renamed = harness.profiles.load("Beta").unwrap();
    assert_eq!(renamed.steam.launcher.display_name, "Beta");
    assert_eq!(harness.settings.load().unwrap().last_used_profile, "Beta");
    let base = &harness.profiles.base_path;
    assert!(base.join("Beta.mangohud.conf").exists());
    assert!(!base.join("Alpha.mangohud.conf").exists());
    assert_eq!(
        harness.next_event().await,
        Some(changed(
            ProfileChangeReason::Renamed {
                from: "Alpha".to_string()
            },
            "Beta"
        ))
    );
    assert_eq!(harness.next_event().await, None, "rename publishes once");
}

#[tokio::test]
async fn rename_without_exported_launcher_reports_none_and_keeps_other_last_used() {
    let harness = Harness::new(Metadata::Enabled);
    harness
        .profiles
        .save("Alpha", &steam_profile(&home(&harness)))
        .unwrap();
    harness
        .settings
        .save(&AppSettingsData {
            last_used_profile: "Other".to_string(),
            ..AppSettingsData::default()
        })
        .unwrap();

    let had_launcher = harness
        .writer
        .rename("Alpha".to_string(), "Beta".to_string())
        .await
        .unwrap()
        .into_output();

    assert!(!had_launcher);
    assert_eq!(harness.settings.load().unwrap().last_used_profile, "Other");
}

#[tokio::test]
async fn rename_with_poisoned_settings_mutex_still_commits_and_publishes() {
    let mut harness = Harness::new(Metadata::Enabled);
    harness
        .writer
        .save("Alpha".to_string(), steam_profile(&home(&harness)))
        .await
        .unwrap();
    assert!(harness.next_event().await.is_some());
    let profile_id = harness.metadata.lookup_profile_id("Alpha").unwrap();
    // The harness store shares the writer's settings lock: poison it.
    let settings = harness.settings.clone();
    let poisoned = std::thread::spawn(move || {
        let _ = settings.update(|_| -> Result<(), ()> { panic!("poison settings mutex") });
    })
    .join();
    assert!(poisoned.is_err(), "settings mutex poisoned");

    harness
        .writer
        .rename("Alpha".to_string(), "Beta".to_string())
        .await
        .unwrap();

    assert!(harness.profiles.profile_exists("Beta"));
    assert_eq!(
        harness.metadata.lookup_profile_id("Beta").unwrap(),
        profile_id,
        "metadata rename ran before the settings effect"
    );
    assert_eq!(
        harness.next_event().await,
        Some(changed(
            ProfileChangeReason::Renamed {
                from: "Alpha".to_string()
            },
            "Beta"
        ))
    );
}

#[tokio::test]
async fn rename_with_disabled_metadata_still_moves_last_used() {
    let harness = Harness::new(Metadata::Disabled);
    harness
        .profiles
        .save("Alpha", &steam_profile(&home(&harness)))
        .unwrap();
    harness
        .settings
        .save(&AppSettingsData {
            last_used_profile: "Alpha".to_string(),
            ..AppSettingsData::default()
        })
        .unwrap();

    harness
        .writer
        .rename("Alpha".to_string(), "Beta".to_string())
        .await
        .unwrap();

    assert_eq!(harness.settings.load().unwrap().last_used_profile, "Beta");
}

#[tokio::test]
async fn rename_to_same_name_is_a_silent_no_op() {
    let mut harness = Harness::new(Metadata::Enabled);
    let profile = steam_profile(&home(&harness));
    harness.profiles.save("Alpha", &profile).unwrap();
    let info = export_launcher(&home(&harness), &profile);

    let had_launcher = harness
        .writer
        .rename("Alpha".to_string(), " Alpha ".to_string())
        .await
        .unwrap()
        .into_output();

    assert!(!had_launcher);
    assert!(!launcher_removed(&info), "no-op rename keeps launchers");
    assert_eq!(harness.next_event().await, None);
}

#[tokio::test]
async fn save_with_disabled_metadata_succeeds_with_warning() {
    let mut harness = Harness::new(Metadata::Disabled);

    harness
        .writer
        .save("Alpha".to_string(), steam_profile(&home(&harness)))
        .await
        .unwrap();

    assert!(harness.profiles.profile_exists("Alpha"));
    assert_eq!(
        harness.next_event().await,
        Some(changed(ProfileChangeReason::Saved, "Alpha"))
    );
}

#[tokio::test]
async fn save_rejects_invalid_runtime_steam_app_id_without_writing() {
    let mut harness = Harness::new(Metadata::Enabled);
    let mut profile = steam_profile(&home(&harness));
    profile.runtime.steam_app_id = "not-a-number".to_string();

    let error = harness
        .writer
        .save("Alpha".to_string(), profile)
        .await
        .unwrap_err();

    assert_eq!(
        error.kind(),
        crate::AppErrorKind::Validation {
            field: "runtime.steam_app_id",
        }
    );
    assert!(error.message().contains("Invalid Steam App ID"));
    assert!(!harness.profiles.profile_exists("Alpha"));
    assert_eq!(harness.next_event().await, None);
}

#[tokio::test]
async fn save_normalizes_non_normalized_profile_before_writing() {
    let harness = Harness::new(Metadata::Disabled);
    let mut profile = GameProfile::default();
    profile.game.name = "   ".to_string();
    profile.game.executable_path = "/games/synthetic/EldenRing.exe".to_string();
    profile.trainer.kind = "  standalone  ".to_string();
    profile.steam.launcher.display_name = "  Elden Ring - Trainer  ".to_string();
    profile.runtime.prefix_path = "  /prefixes/elden  ".to_string();
    profile.runtime.proton_path = "  /compat/proton  ".to_string();
    profile.runtime.working_directory = "  /games/synthetic  ".to_string();
    profile.runtime.umu_store = "  GOG  ".to_string();
    profile.runtime.umu_codename = "  elden_ring  ".to_string();
    profile.launch.command_arguments.enabled_argument_ids = vec![
        "  force_vulkan  ".to_string(),
        "force_vulkan".to_string(),
        "   ".to_string(),
    ];
    profile.launch.command_arguments.custom_args = vec![
        "   ".to_string(),
        "  --dx11  ".to_string(),
        "\t".to_string(),
    ];

    harness
        .writer
        .save("Elden".to_string(), profile)
        .await
        .unwrap();

    let saved = harness.profiles.load("Elden").unwrap();
    assert_eq!(saved.game.name, "EldenRing");
    assert_eq!(saved.launch.method, "proton_run");
    assert!(!saved.steam.enabled);
    assert_eq!(saved.trainer.kind, "standalone");
    assert_eq!(saved.steam.launcher.display_name, "Elden Ring");
    assert_eq!(saved.runtime.prefix_path, "/prefixes/elden");
    assert_eq!(saved.runtime.proton_path, "/compat/proton");
    assert_eq!(saved.runtime.working_directory, "/games/synthetic");
    assert_eq!(saved.runtime.umu_store, "gog");
    assert_eq!(saved.runtime.umu_codename, "elden_ring");
    assert_eq!(
        saved.launch.command_arguments.enabled_argument_ids,
        vec!["force_vulkan"]
    );
    assert_eq!(saved.launch.command_arguments.custom_args, vec!["--dx11"]);
}

#[tokio::test]
async fn save_new_profile_applies_settings_default_launch_method_before_normalizing() {
    let harness = Harness::new(Metadata::Disabled);
    harness
        .settings
        .save(&AppSettingsData {
            default_launch_method: "steam_applaunch".to_string(),
            ..AppSettingsData::default()
        })
        .unwrap();

    let mut profile = GameProfile::default();
    profile.game.executable_path = "/games/synthetic/game.exe".to_string();

    harness
        .writer
        .save("SteamDefault".to_string(), profile)
        .await
        .unwrap();

    let saved = harness.profiles.load("SteamDefault").unwrap();
    assert_eq!(saved.launch.method, "steam_applaunch");
    assert!(saved.steam.enabled);
}

#[tokio::test]
async fn export_toml_rejects_names_that_would_inject_header_lines() {
    let harness = Harness::new(Metadata::Disabled);

    let error = harness
        .writer
        .export_toml(
            "Alpha\n[game]".to_string(),
            steam_profile(&home(&harness)),
            false,
        )
        .await
        .unwrap_err();

    assert!(matches!(
        error.kind(),
        crate::AppErrorKind::Validation { field: "profile" }
    ));
}

#[tokio::test]
async fn create_writes_a_new_profile_and_publishes_saved() {
    let mut harness = Harness::new(Metadata::Enabled);

    harness
        .writer
        .create(" Alpha ".to_string(), steam_profile(&home(&harness)))
        .await
        .unwrap();

    assert!(harness.profiles.profile_exists("Alpha"));
    assert_eq!(
        harness.next_event().await,
        Some(changed(ProfileChangeReason::Saved, "Alpha"))
    );
}

#[tokio::test]
async fn create_refuses_an_existing_name_without_writing() {
    let mut harness = Harness::new(Metadata::Enabled);
    let mut existing = steam_profile(&home(&harness));
    existing.game.name = "Original".to_string();
    harness.profiles.save("Alpha", &existing).unwrap();
    let mut replacement = steam_profile(&home(&harness));
    replacement.game.name = "Replacement".to_string();

    let error = harness
        .writer
        .create("Alpha".to_string(), replacement)
        .await
        .unwrap_err();

    assert_eq!(error.kind(), crate::AppErrorKind::Conflict);
    assert_eq!(
        harness.profiles.load("Alpha").unwrap().game.name,
        "Original"
    );
    assert_eq!(harness.next_event().await, None);
}
