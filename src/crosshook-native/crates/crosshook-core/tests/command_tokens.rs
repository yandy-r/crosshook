//! Tests for the launch-preview highlighter in `crosshook_core::launch::command_tokens`.

use crosshook_core::launch::preview::{
    EnvVarSource, GamescopeDecisionPreview, LaunchPreview, PreviewEnvVar, PreviewValidation,
    ProtonSetup, ResolvedLaunchMethod,
};
use crosshook_core::launch::{highlight_launch_preview, CommandHighlightRole};

fn make_preview() -> LaunchPreview {
    LaunchPreview {
        resolved_method: ResolvedLaunchMethod::ProtonRun,
        validation: PreviewValidation { issues: Vec::new() },
        environment: Some(vec![
            PreviewEnvVar {
                key: "DXVK_HUD".to_string(),
                value: "fps".to_string(),
                source: EnvVarSource::ProfileCustom,
            },
            PreviewEnvVar {
                key: "MALICIOUS".to_string(),
                value: "<script>alert(\"x\")</script> $()\nnext".to_string(),
                source: EnvVarSource::ProfileCustom,
            },
            PreviewEnvVar {
                key: "HOME".to_string(),
                value: "/home/devuser".to_string(),
                source: EnvVarSource::Host,
            },
        ]),
        cleared_variables: Vec::new(),
        wrappers: Some(vec!["gamescope".to_string(), "mangohud".to_string()]),
        wrapper_details: None,
        effective_command: Some(
            "gamescope -- mangohud /usr/bin/proton run /games/synthetic quest/game.exe --flag"
                .to_string(),
        ),
        directives_error: None,
        steam_launch_options: None,
        proton_setup: Some(ProtonSetup {
            wine_prefix_path: "/prefixes/synthetic".to_string(),
            compat_data_path: "/steam/compatdata/9999001".to_string(),
            steam_client_install_path: "/steam/root".to_string(),
            proton_executable: "/usr/bin/proton".to_string(),
            umu_run_path: None,
        }),
        working_directory: "/games/synthetic quest".to_string(),
        game_executable: "/games/synthetic quest/game.exe".to_string(),
        game_executable_name: "game.exe".to_string(),
        trainer: None,
        generated_at: "2026-04-23T12:00:00.000Z".to_string(),
        display_text: String::new(),
        gamescope_active: false,
        gamescope_decision: GamescopeDecisionPreview {
            enabled: false,
            allow_nested: false,
            inside_gamescope_session: false,
            active: false,
            reason: String::new(),
            mangohud_folded_into_gamescope: false,
        },
        umu_decision: None,
    }
}

// ── highlight_launch_preview ────────────────────────────────────────────────

#[test]
fn preview_highlighter_emits_expected_roles_and_excludes_host_env() {
    let spans = highlight_launch_preview(&make_preview());

    assert!(spans.iter().any(|s| {
        s.role == CommandHighlightRole::Comment && s.text.contains("proton_run launch preview")
    }));
    assert!(spans
        .iter()
        .any(|s| s.role == CommandHighlightRole::EnvKey && s.text == "DXVK_HUD"));
    assert!(spans
        .iter()
        .any(|s| s.role == CommandHighlightRole::Value && s.text == "\"fps\""));
    assert!(!spans.iter().any(|s| s.text == "HOME"));
    assert!(spans
        .iter()
        .any(|s| s.role == CommandHighlightRole::Binary && s.text == "gamescope"));
    assert!(spans.iter().any(|s| {
        s.role == CommandHighlightRole::Binary && s.text == "/games/synthetic quest/game.exe"
    }));
    assert!(spans
        .iter()
        .any(|s| s.role == CommandHighlightRole::Flag && s.text == "--flag"));
}

#[test]
fn preview_highlighter_json_encodes_unsafe_env_values_as_plain_text() {
    let spans = highlight_launch_preview(&make_preview());
    let expected = serde_json::to_string("<script>alert(\"x\")</script> $()\nnext").unwrap();
    assert!(spans
        .iter()
        .any(|s| s.role == CommandHighlightRole::Value && s.text == expected));
}

#[test]
fn preview_highlighter_does_not_promote_bare_double_dash_or_non_flag_hyphen_tokens() {
    let mut preview = make_preview();
    preview.effective_command = Some(
        "gamescope -- mangohud /usr/bin/proton run /games/synthetic quest/game.exe --flag -=bad"
            .to_string(),
    );

    let spans = highlight_launch_preview(&preview);
    assert!(spans
        .iter()
        .any(|s| s.role == CommandHighlightRole::Flag && s.text == "--flag"));
    assert!(!spans.iter().any(|s| s.text == "--"));
    // A game argument that is not a flag shows as a value, never as a flag.
    assert!(!spans
        .iter()
        .any(|s| s.role == CommandHighlightRole::Flag && s.text == "-=bad"));
    assert!(spans
        .iter()
        .any(|s| s.role == CommandHighlightRole::Value && s.text == "-=bad"));
}

#[test]
fn preview_highlighter_shows_ellipsis_when_flags_exceed_cap() {
    let mut preview = make_preview();
    preview.wrappers = Some(Vec::new());
    let many_flags: Vec<String> = (0..10).map(|i| format!("--opt{i}")).collect();
    preview.effective_command = Some(format!(
        "/usr/bin/proton run /games/synthetic quest/game.exe {}",
        many_flags.join(" ")
    ));

    let spans = highlight_launch_preview(&preview);
    assert!(spans
        .iter()
        .any(|s| s.role == CommandHighlightRole::Flag && s.text == "--opt0"));
    assert!(spans
        .iter()
        .any(|s| s.role == CommandHighlightRole::Flag && s.text == "--opt7"));
    assert!(!spans.iter().any(|s| s.text == "--opt8"));
    assert!(spans
        .iter()
        .any(|s| s.role == CommandHighlightRole::Comment && s.text == "…"));
}

#[test]
fn preview_highlighter_keeps_wrapper_binaries_separate_from_effective_command() {
    let spans = highlight_launch_preview(&make_preview());

    let gamescope_count = spans
        .iter()
        .filter(|s| s.role == CommandHighlightRole::Binary && s.text == "gamescope")
        .count();
    let mangohud_count = spans
        .iter()
        .filter(|s| s.role == CommandHighlightRole::Binary && s.text == "mangohud")
        .count();
    assert_eq!(gamescope_count, 1);
    assert_eq!(mangohud_count, 1);
    assert!(!spans.iter().any(|s| s.text == "--"));
}

/// The command line the highlighted spans spell, without the comment line.
fn command_line(preview: &LaunchPreview) -> String {
    let text: String = highlight_launch_preview(preview)
        .into_iter()
        .map(|span| span.text)
        .collect();
    text.split_once('\n')
        .map(|(_, line)| line.trim_end().to_owned())
        .unwrap_or(text)
}

/// YAN-3232: an active gamescope shows its own flags, values included, in
/// front of the wrappers; only the game's arguments follow the game.
#[test]
fn preview_highlighter_puts_the_gamescope_invocation_before_the_game() {
    let mut preview = make_preview();
    preview.environment = Some(Vec::new());
    preview.wrappers = Some(vec!["mangohud".to_string(), "gamemoderun".to_string()]);
    preview.gamescope_active = true;
    preview.gamescope_decision.mangohud_folded_into_gamescope = true;
    preview.effective_command = Some(
        "gamescope -w 1920 -h 1080 -W 2560 -H 1440 -f --mangoapp -- gamemoderun /usr/bin/proton waitforexitandrun /games/synthetic quest/game.exe -dx11 -screen-width 1920"
            .to_string(),
    );
    assert_eq!(
        command_line(&preview),
        "gamescope -w 1920 -h 1080 -W 2560 -H 1440 -f --mangoapp -- gamemoderun /usr/bin/proton run /games/synthetic quest/game.exe -dx11 -screen-width 1920"
    );
}

#[test]
fn preview_highlighter_takes_steam_arguments_after_the_command_placeholder() {
    let mut preview = make_preview();
    preview.resolved_method = ResolvedLaunchMethod::SteamApplaunch;
    preview.environment = Some(Vec::new());
    preview.wrappers = Some(Vec::new());
    preview.proton_setup = None;
    preview.gamescope_active = true;
    preview.effective_command =
        Some("DXVK_HUD=fps gamescope -w 1280 -f -- mangohud %command% -novid".to_string());
    assert_eq!(
        command_line(&preview),
        "gamescope -w 1280 -f -- /games/synthetic quest/game.exe -novid"
    );
}

#[test]
fn preview_highlighter_sanitizes_and_truncates_long_non_ascii_comment_fields() {
    let mut preview = make_preview();
    preview.game_executable_name = format!("{}日本語\x07\n", "a".repeat(80));

    let spans = highlight_launch_preview(&preview);
    let expected = format!(" for {}…", "a".repeat(64));
    assert!(spans
        .iter()
        .any(|s| s.role == CommandHighlightRole::Comment && s.text == expected));
}
