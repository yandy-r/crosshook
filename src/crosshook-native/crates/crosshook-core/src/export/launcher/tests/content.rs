use super::super::content::build_trainer_script_content;
use super::fixtures::make_gamescope_request;
use crate::profile::{GamescopeConfig, TrainerLoadingMode};
use crate::settings::UmuPreference;
use serde_json::json;

#[test]
fn gamescope_disabled_script_unchanged() {
    let request = make_gamescope_request(
        GamescopeConfig::default(),
        TrainerLoadingMode::SourceDirectory,
    );
    let content = build_trainer_script_content(&request, "Test Game");
    assert!(!content.contains("_GAMESCOPE_ARGS"));
    assert!(!content.contains("_GS_PREFIX"));
    assert!(!content.contains("gamescope"));
    assert!(content.contains(r#"exec "$PROTON" run "$trainer_host_path""#));
    assert!(content.contains(r#"exec umu-run "$trainer_host_path""#));
}

#[test]
fn custom_environment_is_exported_before_gamescope_and_proton() {
    let request = make_gamescope_request(
        GamescopeConfig {
            enabled: true,
            fullscreen: true,
            ..Default::default()
        },
        TrainerLoadingMode::SourceDirectory,
    );
    let mut serialized = serde_json::to_value(request).expect("serialize request");
    serialized["custom_env_vars"] = json!({
        "DRI_PRIME": "pci-0000_0a_00_0!",
        "TRAINER_NOTE": "owner's eGPU",
    });
    let request = serde_json::from_value(serialized).expect("deserialize request");

    let content = build_trainer_script_content(&request, "Test Game");

    assert!(content.contains("export DRI_PRIME='pci-0000_0a_00_0!'"));
    assert!(content.contains("export TRAINER_NOTE='owner'\"'\"'s eGPU'"));
    let custom_env_offset = content
        .find("export DRI_PRIME=")
        .expect("custom env export");
    let gamescope_offset = content.find("_GAMESCOPE_ARGS=(").expect("gamescope setup");
    assert!(custom_env_offset < gamescope_offset);
}

#[test]
fn launcher_export_rejects_custom_environment_keys_that_bash_cannot_export() {
    let request = make_gamescope_request(
        GamescopeConfig::default(),
        TrainerLoadingMode::SourceDirectory,
    );
    let mut serialized = serde_json::to_value(request).expect("serialize request");
    serialized["custom_env_vars"] = json!({ "NOT-A-SHELL-NAME": "value" });
    let request = serde_json::from_value(serialized).expect("deserialize request");

    assert!(super::super::types::validate(&request).is_err());
}

#[test]
fn gamescope_enabled_source_directory_wraps_exec() {
    let request = make_gamescope_request(
        GamescopeConfig {
            enabled: true,
            internal_width: Some(800),
            internal_height: Some(400),
            fullscreen: true,
            ..Default::default()
        },
        TrainerLoadingMode::SourceDirectory,
    );
    let content = build_trainer_script_content(&request, "Test Game");
    assert!(content.contains("_GAMESCOPE_ARGS=("));
    assert!(content.contains("'-f'"));
    assert!(content.contains("'-w' '800'"));
    assert!(content.contains("'-h' '400'"));
    assert!(content.contains("GAMESCOPE_WAYLAND_DISPLAY"));
    assert!(content.contains(r#"exec "${_GS_PREFIX[@]}" "$PROTON" run "$trainer_host_path""#));
    assert!(content.contains(r#"exec "${_GS_PREFIX[@]}" umu-run "$trainer_host_path""#));
}

#[test]
fn gamescope_enabled_copy_to_prefix_wraps_exec() {
    let request = make_gamescope_request(
        GamescopeConfig {
            enabled: true,
            fullscreen: true,
            ..Default::default()
        },
        TrainerLoadingMode::CopyToPrefix,
    );
    let content = build_trainer_script_content(&request, "Test Game");
    assert!(content.contains("_GAMESCOPE_ARGS=("));
    assert!(
        content.contains(r#"exec "${_GS_PREFIX[@]}" "$PROTON" run "$staged_trainer_windows_path""#)
    );
    assert!(content.contains(r#"exec "${_GS_PREFIX[@]}" umu-run "$staged_trainer_windows_path""#));
}

#[test]
fn gamescope_allow_nested_skips_guard() {
    let request = make_gamescope_request(
        GamescopeConfig {
            enabled: true,
            allow_nested: true,
            fullscreen: true,
            ..Default::default()
        },
        TrainerLoadingMode::SourceDirectory,
    );
    let content = build_trainer_script_content(&request, "Test Game");
    assert!(!content.contains("GAMESCOPE_WAYLAND_DISPLAY"));
    assert!(content.contains("_GS_PREFIX=("));
}

#[test]
fn gamescope_fullscreen_always_present() {
    let request = make_gamescope_request(
        GamescopeConfig {
            enabled: true,
            fullscreen: false,
            internal_width: Some(1280),
            internal_height: Some(720),
            ..Default::default()
        },
        TrainerLoadingMode::SourceDirectory,
    );
    let content = build_trainer_script_content(&request, "Test Game");
    assert!(
        content.contains("'-f'"),
        "fullscreen flag must always be present for trainer gamescope"
    );
}

#[test]
fn gamescope_script_does_not_override_display() {
    let request = make_gamescope_request(
        GamescopeConfig {
            enabled: true,
            fullscreen: true,
            ..Default::default()
        },
        TrainerLoadingMode::SourceDirectory,
    );
    let content = build_trainer_script_content(&request, "Test Game");
    assert!(!content.contains("pgrep -x wineserver"));
    assert!(!content.contains("DISPLAY="));
    assert!(content.contains("gamescope"));
}

#[test]
fn network_isolation_enabled_generates_runtime_probe_and_exec() {
    let mut request = make_gamescope_request(
        GamescopeConfig::default(),
        TrainerLoadingMode::SourceDirectory,
    );
    request.network_isolation = true;
    let content = build_trainer_script_content(&request, "Test Game");
    assert!(content.contains("# Network isolation: enabled"));
    assert!(content.contains("if unshare --net true"));
    assert!(content.contains("_NET_PREFIX=(unshare --net)"));
    assert!(content.contains("WARNING: unshare --net unavailable"));
    assert!(content.contains(r#"exec "${_NET_PREFIX[@]}" "$PROTON" run"#));
    assert!(content.contains(r#"exec "${_NET_PREFIX[@]}" umu-run"#));
}

#[test]
fn network_isolation_disabled_no_unshare_in_exec() {
    let mut request = make_gamescope_request(
        GamescopeConfig::default(),
        TrainerLoadingMode::SourceDirectory,
    );
    request.network_isolation = false;
    let content = build_trainer_script_content(&request, "Test Game");
    assert!(content.contains("# Network isolation: disabled"));
    assert!(!content.contains("unshare"));
}

#[test]
fn network_isolation_with_gamescope_uses_both_prefixes() {
    let mut request = make_gamescope_request(
        GamescopeConfig {
            enabled: true,
            fullscreen: true,
            ..Default::default()
        },
        TrainerLoadingMode::CopyToPrefix,
    );
    request.network_isolation = true;
    let content = build_trainer_script_content(&request, "Test Game");
    assert!(content.contains(r#"exec "${_GS_PREFIX[@]}" "${_NET_PREFIX[@]}" "$PROTON" run"#));
    assert!(content.contains(r#"exec "${_GS_PREFIX[@]}" "${_NET_PREFIX[@]}" umu-run"#));
}

#[test]
fn build_exec_line_emits_umu_probe_and_dual_exec() {
    let request = make_gamescope_request(
        GamescopeConfig::default(),
        TrainerLoadingMode::SourceDirectory,
    );
    let content = build_trainer_script_content(&request, "Test Game");
    assert!(content.contains("command -v umu-run"));
    assert!(content.contains("_UMU_AVAILABLE=1"));
    assert!(content.contains(r#"exec "$PROTON" run"#));
    assert!(content.contains("exec umu-run"));
}

#[test]
fn proton_preference_bypasses_umu_run_for_exports() {
    let mut request = make_gamescope_request(
        GamescopeConfig::default(),
        TrainerLoadingMode::SourceDirectory,
    );
    request.umu_preference = UmuPreference::Proton;
    request.umu_game_id = "custom-77".to_string();
    request.runtime_steam_app_id = "9000".to_string();

    let content = build_trainer_script_content(&request, "Test Game");

    assert!(!content.contains("command -v umu-run"));
    assert!(!content.contains("exec umu-run"));
    assert!(!content.contains("export GAMEID="));
    assert!(content.contains("unset GAMEID PROTON_VERB PROTONPATH"));
    assert!(content.contains(r#"exec "$PROTON" run "$trainer_host_path""#));
}

#[test]
fn umu_export_emits_trainer_env_contract_with_runtime_precedence() {
    let mut request = make_gamescope_request(
        GamescopeConfig::default(),
        TrainerLoadingMode::SourceDirectory,
    );
    request.umu_preference = UmuPreference::Umu;
    request.steam_app_id = "12345".to_string();
    request.runtime_steam_app_id = "67890".to_string();
    request.umu_game_id = "custom-override".to_string();

    let content = build_trainer_script_content(&request, "Test Game");

    assert!(content.contains("export GAMEID='custom-override'"));
    assert!(
        content.contains("online lookup is resolved during CrossHook launch and preview commands")
    );
    assert!(content.contains("export PROTON_VERB='runinprefix'"));
    assert!(content.contains("export PROTONPATH='/opt/proton'"));
    assert!(content.contains("WARNING: umu preference requested but umu-run is unavailable"));
    assert!(content.contains("unset GAMEID PROTON_VERB PROTONPATH"));
}

#[test]
fn umu_export_maps_a_steam_app_id_to_a_umu_gameid_and_exports_it() {
    let mut request = make_gamescope_request(
        GamescopeConfig::default(),
        TrainerLoadingMode::SourceDirectory,
    );
    request.umu_preference = UmuPreference::Umu;
    request.runtime_steam_app_id = "2322010".to_string();

    let content = build_trainer_script_content(&request, "Test Game");

    assert!(content.contains("export GAMEID='umu-2322010'"));
    for key in ["SteamAppId", "SteamGameId", "STEAM_COMPAT_APP_ID"] {
        assert!(
            content.contains(&format!("export {key}='2322010'")),
            "{key}"
        );
    }
}

#[test]
fn export_without_a_usable_steam_app_id_exports_none() {
    let mut request = make_gamescope_request(
        GamescopeConfig::default(),
        TrainerLoadingMode::SourceDirectory,
    );
    request.runtime_steam_app_id = "0".to_string();

    let content = build_trainer_script_content(&request, "Test Game");

    assert!(content.contains("export GAMEID='umu-0'"));
    assert!(!content.contains("SteamAppId"));
}

#[test]
fn custom_steam_app_id_wins_in_exports_and_drives_the_gameid() {
    let mut request = make_gamescope_request(
        GamescopeConfig::default(),
        TrainerLoadingMode::SourceDirectory,
    );
    request.umu_preference = UmuPreference::Umu;
    request.steam_app_id = "2322010".to_string();
    request
        .custom_env_vars
        .insert("SteamAppId".to_string(), "111".to_string());

    let content = build_trainer_script_content(&request, "Test Game");

    let derived = content
        .find("export SteamAppId='2322010'")
        .expect("derived");
    let custom = content.find("export SteamAppId='111'").expect("custom");
    assert!(derived < custom, "custom value must be exported last");
    assert!(content.contains("export GAMEID='umu-111'"));
}

#[test]
fn umu_export_points_wineprefix_at_the_compat_data_root() {
    let request = make_gamescope_request(
        GamescopeConfig::default(),
        TrainerLoadingMode::SourceDirectory,
    );

    let content = build_trainer_script_content(&request, "Test Game");

    let umu_branch = content
        .split("if [ \"$_UMU_AVAILABLE\" = \"1\" ]; then")
        .nth(1)
        .and_then(|rest| rest.split("\nelse\n").next())
        .expect("umu branch");
    assert!(umu_branch.contains("export WINEPREFIX=\"$STEAM_COMPAT_DATA_PATH\""));
    let direct_branch = content.split("\nelse\n").last().expect("direct branch");
    assert!(!direct_branch.contains("export WINEPREFIX"));
}

#[test]
fn umu_export_keeps_a_custom_wineprefix() {
    let mut request = make_gamescope_request(
        GamescopeConfig::default(),
        TrainerLoadingMode::SourceDirectory,
    );
    request
        .custom_env_vars
        .insert("WINEPREFIX".to_string(), "/custom/prefix".to_string());

    let content = build_trainer_script_content(&request, "Test Game");

    assert!(!content.contains("export WINEPREFIX=\"$STEAM_COMPAT_DATA_PATH\""));
}

/// A Proton dir that ships protonfixes (GE-Proton, UMU-Proton).
fn ge_proton() -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().expect("proton dir");
    std::fs::create_dir(dir.path().join("protonfixes")).expect("protonfixes");
    let proton = dir.path().join("proton").to_string_lossy().into_owned();
    (dir, proton)
}

#[test]
fn auto_export_of_a_steam_compatdata_game_runs_the_trainer_on_direct_proton() {
    let (_ge, proton) = ge_proton();
    let mut request = make_gamescope_request(
        GamescopeConfig::default(),
        TrainerLoadingMode::SourceDirectory,
    );
    request.proton_path = proton;
    request.runtime_steam_app_id = "2322010".to_string();
    assert_eq!(request.umu_preference, UmuPreference::Auto);

    let content = build_trainer_script_content(&request, "Test Game");

    assert!(!content.contains("umu-run"));
    assert!(!content.contains("export GAMEID"));
    assert!(
        content.contains("# umu preference auto: Steam app 2322010 in a Steam compatdata prefix")
    );
    assert!(content.contains(r#"exec "$PROTON" run"#));
    assert!(content.contains("export SteamAppId='2322010'"));
}

#[test]
fn auto_export_keeps_umu_for_an_explicit_gameid_a_standalone_prefix_or_valve_proton() {
    let (_ge, proton) = ge_proton();
    let mut valve = make_gamescope_request(
        GamescopeConfig::default(),
        TrainerLoadingMode::SourceDirectory,
    );
    valve.runtime_steam_app_id = "2322010".to_string();
    assert!(build_trainer_script_content(&valve, "Test Game").contains("exec umu-run"));

    let mut explicit = make_gamescope_request(
        GamescopeConfig::default(),
        TrainerLoadingMode::SourceDirectory,
    );
    explicit.proton_path = proton.clone();
    explicit.runtime_steam_app_id = "2322010".to_string();
    explicit.umu_game_id = "umu-custom".to_string();
    assert!(build_trainer_script_content(&explicit, "Test Game").contains("exec umu-run"));

    let mut standalone = make_gamescope_request(
        GamescopeConfig::default(),
        TrainerLoadingMode::SourceDirectory,
    );
    standalone.proton_path = proton;
    standalone.runtime_steam_app_id = "2322010".to_string();
    standalone.prefix_path = "/home/u/Games/prefixes/game".to_string();
    assert!(build_trainer_script_content(&standalone, "Test Game").contains("exec umu-run"));
}

/// YAN-3534: reserved custom env keys are left out of the exported launcher,
/// as the launch leaves them out, and each one is named in a comment.
#[test]
fn reserved_custom_environment_keys_are_left_out_of_the_launcher() {
    let mut request = make_gamescope_request(
        GamescopeConfig::default(),
        TrainerLoadingMode::SourceDirectory,
    );
    for (key, value) in [
        ("LD_PRELOAD", "/tmp/dropped-preload.so"),
        ("PATH", "/tmp/dropped-path"),
        ("path", "/tmp/dropped-lower-path"),
        ("STEAM_COMPAT_DATA_PATH", "/tmp/dropped-compat"),
        ("DXVK_HUD", "fps"),
    ] {
        request
            .custom_env_vars
            .insert(key.to_string(), value.to_string());
    }

    assert!(super::super::types::validate(&request).is_ok());
    let content = build_trainer_script_content(&request, "Test Game");

    assert!(!content.contains("/tmp/dropped"), "{content}");
    assert!(content.contains("export DXVK_HUD='fps'"));
    for key in ["LD_PRELOAD", "PATH", "path", "STEAM_COMPAT_DATA_PATH"] {
        assert!(
            content.contains(&format!(
                "# Left out reserved custom environment variable \"{key}\"; CrossHook manages it.\n"
            )),
            "{key}: {content}"
        );
    }
}

/// A reserved key is never written, so a shape bash cannot export does not
/// refuse the export.
#[test]
fn reserved_custom_environment_key_shape_does_not_refuse_the_export() {
    let mut request = make_gamescope_request(
        GamescopeConfig::default(),
        TrainerLoadingMode::SourceDirectory,
    );
    request
        .custom_env_vars
        .insert("LD_PRELOAD-X\nrm -rf /".to_string(), "x".to_string());

    assert!(super::super::types::validate(&request).is_ok());
    let content = build_trainer_script_content(&request, "Test Game");

    assert!(!content.contains("\nrm -rf /"), "{content}");
    assert!(content.contains("\"LD_PRELOAD-X\\nrm -rf /\""));
}

/// The kept exception: an exact custom `WINEPREFIX` is still exported.
#[test]
fn custom_wineprefix_is_still_exported() {
    let mut request = make_gamescope_request(
        GamescopeConfig::default(),
        TrainerLoadingMode::SourceDirectory,
    );
    request
        .custom_env_vars
        .insert("WINEPREFIX".to_string(), "/custom/prefix".to_string());
    request
        .custom_env_vars
        .insert("wineprefix".to_string(), "/tmp/dropped".to_string());

    let content = build_trainer_script_content(&request, "Test Game");

    assert!(content.contains("export WINEPREFIX='/custom/prefix'"));
    assert!(!content.contains("/tmp/dropped"));
    assert!(!content.contains("Left out reserved custom environment variable \"WINEPREFIX\""));
}
