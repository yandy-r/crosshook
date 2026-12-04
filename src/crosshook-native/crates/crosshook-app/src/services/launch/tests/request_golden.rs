use std::fs;
use std::path::Path;

use crosshook_core::launch::{LaunchRequest, LaunchRequestError};
use crosshook_core::profile::{GameProfile, GamescopeConfig, MangoHudConfig};
use crosshook_core::settings::UmuPreference;
use serde::Deserialize;
use serde_json::{json, Value};

use super::helpers::{Harness, Metadata};
use crate::AppErrorKind;

#[derive(Deserialize)]
struct Capture {
    profile: GameProfile,
    steam_client_path: String,
    profile_name: String,
    umu_default: UmuPreference,
    request: Value,
}

/// Translate the old Classic wire defaults into the Rust output's Serde form.
/// All unrelated keys are compared verbatim, including any unexpected fields.
fn classic_wire_json(mut request: Value) -> Value {
    let Some(fields) = request.as_object_mut() else {
        return request;
    };
    fields.entry("profile_name").or_insert(Value::Null);
    fields
        .entry("trainer_loading_mode")
        .or_insert(json!("source_directory"));

    let gamescope_default = json!(GamescopeConfig::default());
    let mangohud_default = json!(MangoHudConfig::default());
    for key in ["gamescope", "trainer_gamescope"] {
        if let Some(config) = fields.get_mut(key).and_then(Value::as_object_mut) {
            if config.get("extra_args") == Some(&json!([])) {
                config.remove("extra_args");
            }
        }
    }
    for (section, keys) in [
        ("optimizations", &["enabled_option_ids"][..]),
        (
            "command_arguments",
            &["enabled_argument_ids", "custom_args"][..],
        ),
    ] {
        if let Some(config) = fields.get_mut(section).and_then(Value::as_object_mut) {
            for key in keys.iter().copied() {
                if config.get(key) == Some(&json!([])) {
                    config.remove(key);
                }
            }
        }
    }
    for (key, omitted_default) in [
        ("command_arguments", json!({})),
        ("custom_env_vars", json!({})),
        ("gamescope", gamescope_default.clone()),
        ("trainer_gamescope", gamescope_default),
        ("mangohud", mangohud_default),
        ("pre_launch_hooks", json!([])),
        ("post_exit_hooks", json!([])),
    ] {
        if fields.get(key) == Some(&omitted_default) {
            fields.remove(key);
        }
    }
    if let Some(runtime) = fields.get_mut("runtime").and_then(Value::as_object_mut) {
        for key in ["steam_app_id", "umu_game_id", "umu_store", "umu_codename"] {
            if runtime.get(key) == Some(&json!("")) {
                runtime.remove(key);
            }
        }
    }
    request
}

#[test]
fn classic_requests_match_captured_typescript_wire_json() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/classic_launch_requests");
    let fixtures = fs::read_dir(dir)
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(fixtures.len(), 14);

    for fixture in fixtures {
        let path = fixture.path();
        let Capture {
            profile,
            steam_client_path,
            profile_name,
            umu_default,
            request,
        } = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();

        let method = crosshook_core::profile::resolve_launch_method(&profile);
        let actual = match LaunchRequest::from_profile(
            &profile,
            method,
            &steam_client_path,
            &profile_name,
            umu_default,
        ) {
            Ok(request) => Some(request),
            Err(LaunchRequestError::MissingGamePath) => None,
            Err(error) => panic!("{}: {error}", path.display()),
        };
        assert_eq!(
            serde_json::to_value(actual).unwrap(),
            classic_wire_json(request),
            "{}",
            path.display()
        );
    }
}

#[tokio::test]
async fn saved_name_and_draft_override_use_the_same_builder() {
    let harness = Harness::new(Metadata::Disabled);
    let mut profile = GameProfile::default();
    profile.game.executable_path = "/game.exe".into();
    profile.launch.method = "proton_run".into();
    let steam_root = harness.root.path().join("steam-client");
    fs::create_dir_all(steam_root.join("steamapps/compatdata/12345")).unwrap();
    fs::create_dir_all(steam_root.join("config")).unwrap();
    profile.steam.compatdata_path = steam_root
        .join("steamapps/compatdata/12345")
        .to_string_lossy()
        .into_owned();
    harness.profiles.save("fixture", &profile).unwrap();

    let saved = harness
        .service
        .build_launch_request(Some("fixture".into()), None, None, None, None)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(saved.profile_name.as_deref(), Some("fixture"));
    assert_eq!(saved.game_path, "/game.exe");
    assert_eq!(saved.method, "proton_run");
    assert_eq!(
        saved.steam.steam_client_install_path,
        steam_root.to_string_lossy()
    );

    profile.game.executable_path = "/unsaved.exe".into();
    let configured_root = harness.root.path().join("configured-steam-client");
    fs::create_dir_all(configured_root.join("steamapps")).unwrap();
    fs::create_dir_all(configured_root.join("config")).unwrap();
    let draft = harness
        .service
        .build_launch_request(
            Some("fixture".into()),
            Some(profile.clone()),
            Some(" steam_applaunch ".into()),
            Some(configured_root.to_string_lossy().into_owned()),
            None,
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(draft.profile_name, saved.profile_name);
    assert_eq!(draft.game_path, "/unsaved.exe");
    assert_eq!(draft.method, "steam_applaunch");
    assert_eq!(
        draft.steam.steam_client_install_path,
        configured_root.to_string_lossy()
    );
    assert!(!draft.launch_game_only && !draft.launch_trainer_only);

    let incomplete = harness
        .service
        .build_launch_request(None, Some(GameProfile::default()), None, None, None)
        .await
        .unwrap();
    assert!(incomplete.is_none());

    let error = harness
        .service
        .build_launch_request(None, Some(profile), Some("invalid".into()), None, None)
        .await
        .unwrap_err();
    assert_eq!(
        error.kind(),
        AppErrorKind::Validation {
            field: "method_override"
        }
    );
}
