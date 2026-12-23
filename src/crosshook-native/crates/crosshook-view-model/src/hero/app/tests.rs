use crosshook_app::services::health::{EnrichedProfileHealthReport, OfflineReadinessBrief};
use crosshook_core::profile::{
    GameProfile, HealthIssue, HealthIssueSeverity, HealthStatus, LaunchHook, ProfileHealthReport,
};
use crosshook_core::steam_metadata::{
    SteamAppDetails, SteamGenre, SteamMetadataLookupResult, SteamMetadataLookupState,
};

use super::*;

fn issue(message: &str) -> HealthIssue {
    HealthIssue {
        field: "game.executable_path".into(),
        path: "/x".into(),
        message: message.into(),
        remediation: String::new(),
        severity: HealthIssueSeverity::Warning,
    }
}

#[test]
fn a_steam_profile_shows_its_compatdata_and_proton_paths() {
    let mut profile = GameProfile::default();
    profile.game.name = " Elden Ring ".into();
    profile.game.executable_path = "/games/elden/eldenring.exe".into();
    profile.launch.method = "steam_applaunch".into();
    profile.steam.enabled = true;
    profile.steam.app_id = "1245620".into();
    profile.steam.compatdata_path = "/steam/compatdata/1245620".into();
    profile.steam.proton_path = "/steam/proton".into();
    profile.game.custom_portrait_art_path = " /media/portrait.webp ".into();
    profile.game.custom_background_art_path = " /media/background.webp ".into();
    profile.launch.network_isolation = true;
    profile.pre_launch_hooks = vec![LaunchHook::default()];
    profile.launch.optimizations.enabled_option_ids =
        vec!["disable_steam_input".into(), "show_mangohud_overlay".into()];

    let hero = HeroProfile::from_profile(&profile);
    assert_eq!(hero.game_name, "Elden Ring");
    assert_eq!(hero.method, Some(LaunchMethod::SteamApplaunch));
    assert_eq!(hero.art_app_id, "1245620");
    assert_eq!(hero.custom_portrait_art_path, "/media/portrait.webp");
    assert_eq!(hero.custom_background_art_path, "/media/background.webp");
    assert_eq!(hero.prefix_path, "/steam/compatdata/1245620");
    assert_eq!(hero.proton_path, "/steam/proton");
    assert_eq!(hero.pre_launch_hooks, 1);
    assert_eq!(hero.post_exit_hooks, 0);
    assert_eq!(
        hero.launch_optimizations,
        ["disable_steam_input", "show_mangohud_overlay"]
    );
    assert!(hero.network_isolation);
    assert!(!hero.has_trainer());
}

#[test]
fn hero_art_uses_the_same_method_aware_id_as_editor_fetch() {
    let mut profile = GameProfile::default();
    profile.steam.app_id = "570".into();
    profile.runtime.steam_app_id = "440".into();

    for method in ["proton_run", "native"] {
        profile.launch.method = method.into();
        assert_eq!(HeroProfile::from_profile(&profile).art_app_id, "440");
    }
    profile.launch.method = "steam_applaunch".into();
    assert_eq!(HeroProfile::from_profile(&profile).art_app_id, "570");
}

#[test]
fn hero_checks_both_profile_app_id_fields_for_launch_guidance() {
    let mut profile = GameProfile::default();
    profile.launch.method = "proton_run".into();
    assert!(!HeroProfile::from_profile(&profile).has_steam_app_id);

    profile.steam.app_id = "570".into();
    let hero = HeroProfile::from_profile(&profile);
    assert!(hero.art_app_id.is_empty());
    assert!(hero.has_steam_app_id);

    profile.steam.app_id.clear();
    profile.runtime.steam_app_id = "570".into();
    assert!(HeroProfile::from_profile(&profile).has_steam_app_id);
}

#[test]
fn runtime_paths_win_over_steam_paths() {
    let mut profile = GameProfile::default();
    profile.launch.method = "proton_run".into();
    profile.runtime.prefix_path = "/pfx".into();
    profile.runtime.proton_path = "/proton".into();
    profile.steam.compatdata_path = "/steam/compatdata".into();
    profile.trainer.path = "/t/trainer.exe".into();
    let hero = HeroProfile::from_profile(&profile);
    assert_eq!(hero.method, Some(LaunchMethod::ProtonRun));
    assert_eq!(
        (hero.prefix_path.as_str(), hero.proton_path.as_str()),
        ("/pfx", "/proton")
    );
    assert!(hero.has_trainer());
}

#[test]
fn health_keeps_the_first_five_issues_and_offline_readiness() {
    let report = EnrichedProfileHealthReport {
        core: ProfileHealthReport {
            name: "elden".into(),
            status: HealthStatus::Broken,
            launch_method: "proton_run".into(),
            issues: (0..7).map(|i| issue(&format!("issue {i}"))).collect(),
            checked_at: "2026-12-01T00:00:00Z".into(),
        },
        metadata: None,
        offline_readiness: Some(OfflineReadinessBrief {
            profile_name: "elden".into(),
            score: 40,
            readiness_state: "needs_network".into(),
            trainer_type: "unknown".into(),
            blocking_reasons: vec!["Trainer needs network".into()],
            checked_at: "2026-12-01T00:00:00Z".into(),
            uncached: false,
        }),
    };
    let health = HeroHealth::from(&report);
    assert_eq!(health.level, HealthLevel::Broken);
    assert_eq!(health.issues.len(), HEALTH_ISSUES_SHOWN);
    assert_eq!(health.issues[0].severity, "warning");
    assert_eq!(health.issues[4].message, "issue 4");
    let offline = health.offline.expect("offline readiness");
    assert_eq!(offline.label(), "needs network (40%)");
}

#[test]
fn store_metadata_is_available_only_with_details() {
    let mut result = SteamMetadataLookupResult {
        app_id: "1245620".into(),
        state: SteamMetadataLookupState::Stale,
        app_details: Some(SteamAppDetails {
            name: Some(" ELDEN RING ".into()),
            short_description: Some("  ".into()),
            header_image: None,
            genres: vec![
                SteamGenre {
                    id: "1".into(),
                    description: "Action".into(),
                },
                SteamGenre {
                    id: "2".into(),
                    description: " ".into(),
                },
            ],
        }),
        from_cache: true,
        is_stale: true,
    };
    let meta = StoreMetadata::from(&result);
    assert!(meta.available && meta.stale);
    assert_eq!(meta.name.as_deref(), Some("ELDEN RING"));
    assert_eq!(meta.description, None);
    assert_eq!(meta.genres, ["Action"]);

    result.state = SteamMetadataLookupState::Unavailable;
    assert_eq!(StoreMetadata::from(&result), StoreMetadata::default());
}
