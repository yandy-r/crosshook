use std::fs;

use crosshook_core::launch::{METHOD_NATIVE, METHOD_PROTON_RUN, METHOD_STEAM_APPLAUNCH};
use crosshook_core::profile::{
    CommunityProfileManifest, CommunityProfileMetadata, GameProfile, GameSection, GamescopeConfig,
    GamescopeFilter, HookStage, InjectionFallback, InjectionMethod, InjectionSection,
    InjectionStage, LaunchCommandArgumentsSection, LaunchHook, LaunchOptimizationsSection,
    LaunchSection, LauncherSection, LoadedDllHook, LocalOverrideGameSection,
    LocalOverrideRuntimeSection, LocalOverrideSection, LocalOverrideSteamSection,
    LocalOverrideTrainerSection, MangoHudConfig, MangoHudPosition, RuntimeSection, SteamSection,
    TrainerLoadingMode, TrainerSection,
};
use crosshook_core::settings::UmuPreference;

use super::helpers::Harness;

const PROFILE: &str = "review-fixture";
const GAME: &str = "/fixture/game.exe";
const TRAINER: &str = "/fixture/trainer.exe";
const PREFIX: &str = "/fixture/prefix";
const PROTON: &str = "/fixture/proton";
const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

#[tokio::test]
async fn only_reviewable_fields_reach_the_saved_toml() {
    for method in [METHOD_STEAM_APPLAUNCH, METHOD_PROTON_RUN, METHOD_NATIVE] {
        for from_catalog in [false, true] {
            let app = Harness::new();
            let expected_store = Harness::new();
            let folder = if from_catalog {
                app.subscribe_workspace("https://example.invalid/catalog.git")
            } else {
                app.root.path().to_path_buf()
            };
            let path = folder.join("profile.json");
            let source = full_profile(method);
            let manifest = CommunityProfileManifest::new(
                CommunityProfileMetadata {
                    trainer_sha256: Some(DIGEST.to_owned()),
                    ..CommunityProfileMetadata::default()
                },
                source.clone(),
            );
            let mut json = serde_json::to_value(&manifest).unwrap();
            json["schema_version"] = manifest.schema_version.into();
            fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();
            let review = if from_catalog {
                app.service.prepare_catalog_review(path).await.unwrap()
            } else {
                app.service.prepare_file_review(path).await.unwrap()
            };

            let expected = reviewed_fields(method);
            assert_eq!(
                toml::Value::try_from(review.preview().profile.clone()).unwrap(),
                toml::Value::try_from(expected.clone()).unwrap(),
                "review source: {method}, catalog: {from_catalog}"
            );
            assert_eq!(review.preview().manifest.profile, source);
            for label in [
                "Custom launch environment",
                "Game Gamescope settings",
                "Trainer Gamescope settings",
                "MangoHud settings",
                "Launch optimizations and presets",
                "Launch arguments",
                "Working directory",
                "Pre-launch and post-exit hooks",
                "DLL injection settings",
            ] {
                assert!(review.reset_settings().contains(&label), "{label}");
            }

            // The write boundary receives the complete fixture directly and
            // must enforce the same policy without relying on a UI draft.
            app.service
                .save_reviewed_import(review, PROFILE.to_owned(), source)
                .await
                .unwrap();
            expected_store
                .service
                .writer
                .create(PROFILE.to_owned(), expected)
                .await
                .unwrap();
            let saved = |app: &Harness| {
                let path = app.profiles.base_path.join(format!("{PROFILE}.toml"));
                toml::from_str::<toml::Table>(&fs::read_to_string(path).unwrap()).unwrap()
            };
            assert_eq!(
                saved(&app),
                saved(&expected_store),
                "save source: {method}, catalog: {from_catalog}"
            );
        }
    }
}

// Exhaustive construction makes additions to the profile shape require a
// fixture value and explicit review of whether that field should carry over.
fn full_profile(method: &str) -> GameProfile {
    let gamescope = GamescopeConfig {
        enabled: true,
        internal_width: Some(1280),
        internal_height: Some(720),
        output_width: Some(1920),
        output_height: Some(1080),
        frame_rate_limit: Some(60),
        fsr_sharpness: Some(2),
        upscale_filter: Some(GamescopeFilter::Fsr),
        fullscreen: true,
        borderless: true,
        grab_cursor: true,
        force_grab_cursor: true,
        hdr_enabled: true,
        allow_nested: true,
        extra_args: vec!["--adaptive-sync".into()],
        extra: extra(),
    };
    let optimizations = LaunchOptimizationsSection {
        enabled_option_ids: vec!["fixture-optimization".into()],
        extra: extra(),
    };
    GameProfile {
        game: GameSection {
            name: "Fixture Game".into(),
            executable_path: GAME.into(),
            custom_cover_art_path: "/fixture/cover.png".into(),
            custom_portrait_art_path: "/fixture/portrait.png".into(),
            custom_background_art_path: "/fixture/background.png".into(),
            extra: extra(),
        },
        trainer: TrainerSection {
            path: TRAINER.into(),
            kind: "fixture".into(),
            loading_mode: TrainerLoadingMode::CopyToPrefix,
            trainer_type: "fling".into(),
            required_protontricks: vec!["vcrun2019".into()],
            community_trainer_sha256: DIGEST.into(),
            extra: extra(),
        },
        injection: InjectionSection {
            loaded_hooks: vec![LoadedDllHook {
                id: "fixture-dll".into(),
                name: "Fixture DLL".into(),
                path: "/fixture/hook.dll".into(),
                enabled: true,
                extra: extra(),
            }],
            method: InjectionMethod::ManualMap,
            stage: InjectionStage::GameProcessReady,
            timeout_ms: 123,
            fallback: InjectionFallback::AbortLaunch,
            dll_paths: vec!["/fixture/hook.dll".into()],
            inject_on_launch: vec![true],
            extra: extra(),
        },
        steam: SteamSection {
            enabled: true,
            app_id: "12345".into(),
            compatdata_path: PREFIX.into(),
            proton_path: PROTON.into(),
            launcher: LauncherSection {
                icon_path: "/fixture/icon.png".into(),
                display_name: "Fixture Launcher".into(),
                extra: extra(),
            },
            extra: extra(),
        },
        runtime: RuntimeSection {
            prefix_path: PREFIX.into(),
            proton_path: PROTON.into(),
            working_directory: "/fixture/work".into(),
            steam_app_id: "56789".into(),
            umu_game_id: "umu-12345".into(),
            umu_store: "gog".into(),
            umu_codename: "fixture".into(),
            umu_preference: Some(UmuPreference::Proton),
            extra: extra(),
        },
        launch: LaunchSection {
            method: method.into(),
            optimizations: optimizations.clone(),
            command_arguments: LaunchCommandArgumentsSection {
                enabled_argument_ids: vec!["fixture-argument".into()],
                custom_args: vec!["--windowed".into()],
                extra: extra(),
            },
            presets: [("fixture".into(), optimizations)].into(),
            active_preset: "fixture".into(),
            custom_env_vars: [("COMMUNITY_FIXTURE".into(), "fixture".into())].into(),
            network_isolation: false,
            gamescope: gamescope.clone(),
            trainer_gamescope: gamescope,
            mangohud: MangoHudConfig {
                enabled: true,
                fps_limit: Some(75),
                gpu_stats: true,
                cpu_stats: true,
                ram: true,
                frametime: true,
                battery: true,
                watt: true,
                position: Some(MangoHudPosition::TopLeft),
                extra: extra(),
            },
            extra: extra(),
        },
        local_override: LocalOverrideSection {
            game: LocalOverrideGameSection {
                executable_path: "/fixture/local-game.exe".into(),
                custom_cover_art_path: "/fixture/local-cover.png".into(),
                custom_portrait_art_path: "/fixture/local-portrait.png".into(),
                custom_background_art_path: "/fixture/local-background.png".into(),
                extra: extra(),
            },
            trainer: LocalOverrideTrainerSection {
                path: "/fixture/local-trainer.exe".into(),
                extra_protontricks: vec!["corefonts".into()],
                extra: extra(),
            },
            steam: LocalOverrideSteamSection {
                compatdata_path: "/fixture/local-compatdata".into(),
                proton_path: "/fixture/local-steam-proton".into(),
                extra: extra(),
            },
            runtime: LocalOverrideRuntimeSection {
                prefix_path: "/fixture/local-prefix".into(),
                proton_path: "/fixture/local-proton".into(),
                extra: extra(),
            },
            extra: extra(),
        },
        pre_launch_hooks: vec![hook(HookStage::PreLaunch)],
        post_exit_hooks: vec![hook(HookStage::PostExit)],
        extra: extra(),
    }
}

fn hook(stage: HookStage) -> LaunchHook {
    LaunchHook {
        id: "fixture-hook".into(),
        name: "Fixture hook".into(),
        path: "/fixture/hook.sh".into(),
        stage,
        enabled: true,
        extra: extra(),
    }
}

fn extra() -> toml::Table {
    [("fixture_extra".into(), toml::Value::Boolean(true))]
        .into_iter()
        .collect()
}

fn reviewed_fields(method: &str) -> GameProfile {
    let mut profile = GameProfile::default();
    profile.game.name = "Fixture Game".into();
    profile.game.executable_path = GAME.into();
    profile.launch.method = method.into();
    profile.trainer.community_trainer_sha256 = DIGEST.into();
    if method == METHOD_STEAM_APPLAUNCH {
        profile.steam.enabled = true;
        profile.steam.app_id = "12345".into();
        profile.steam.compatdata_path = PREFIX.into();
        profile.steam.proton_path = PROTON.into();
    }
    if method == METHOD_PROTON_RUN {
        profile.runtime.prefix_path = PREFIX.into();
        profile.runtime.proton_path = PROTON.into();
        profile.runtime.steam_app_id = "56789".into();
        profile.runtime.umu_store = "gog".into();
        profile.runtime.umu_codename = "fixture".into();
        profile.runtime.umu_preference = Some(UmuPreference::Proton);
    }
    if method != METHOD_NATIVE {
        profile.steam.launcher.display_name = "Fixture Launcher".into();
        profile.trainer.path = TRAINER.into();
        profile.trainer.loading_mode = TrainerLoadingMode::CopyToPrefix;
        profile.trainer.trainer_type = "fling".into();
        profile.trainer.required_protontricks = vec!["vcrun2019".into()];
    }
    profile
}
