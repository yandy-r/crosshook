//! The Steam Options preview against the real `LaunchService`: the line is
//! the one Classic's `build_steam_launch_options_command` builds, from the
//! tabs' current records when they hold them.

use crosshook_view_model::launch::options::CommandArgs;

use super::*;

fn request(env_vars: Option<EnvVarRecord>, args: Option<CommandArgs>) -> SteamPreviewRequest {
    SteamPreviewRequest {
        name: GAME.to_owned(),
        env_vars,
        args,
        option_ids: None,
        gamescope: None,
    }
}

/// Classic's call with the profile's saved sections replaced as given.
fn classic_line(fixture: &FixtureApp, env_vars: &EnvVarRecord, custom: &[String]) -> String {
    let profile = on_disk(fixture, GAME);
    let launch = &profile.launch;
    fixture
        .app()
        .services()
        .launch
        .steam_launch_options_command(
            &launch.optimizations.enabled_option_ids,
            env_vars,
            Some(&launch.gamescope),
            &launch.command_arguments.enabled_argument_ids,
            custom,
        )
        .expect("classic line")
}

#[test]
fn the_preview_uses_the_saved_profile_without_overrides() {
    let fixture = fixture_app().expect("fixture app");
    let port = AppLaunchOptions::for_fixture(&fixture);
    classic_environment_save(&fixture, record(&[("DXVK_ASYNC", "1")]));
    let preview = wait(port.steam_preview(request(None, None))).expect("preview");
    let expected = classic_line(&fixture, &record(&[("DXVK_ASYNC", "1")]), &[]);
    assert_eq!(preview.line, expected);
    assert!(preview.line.contains("DXVK_ASYNC=1"), "{}", preview.line);
    assert!(preview.line.contains("%command%"), "{}", preview.line);
}

#[test]
fn the_preview_shows_the_tabs_unsaved_records() {
    let fixture = fixture_app().expect("fixture app");
    let port = AppLaunchOptions::for_fixture(&fixture);
    let before = toml_text(&fixture, GAME);
    let env = record(&[("PROTON_LOG", "1")]);
    let args = CommandArgs {
        enabled_argument_ids: Vec::new(),
        custom_args: vec!["-windowed".to_owned()],
    };
    let preview =
        wait(port.steam_preview(request(Some(env.clone()), Some(args.clone())))).expect("preview");
    assert_eq!(
        preview.line,
        classic_line(&fixture, &env, &args.custom_args)
    );
    assert!(preview.line.contains("PROTON_LOG=1"), "{}", preview.line);
    assert!(preview.line.ends_with("-windowed"), "{}", preview.line);
    assert_eq!(
        toml_text(&fixture, GAME),
        before,
        "a preview writes nothing"
    );
}

#[test]
fn a_missing_profile_fails_the_preview() {
    let fixture = fixture_app().expect("fixture app");
    let port = AppLaunchOptions::for_fixture(&fixture);
    let mut missing = request(None, None);
    missing.name = "no-such-profile".to_owned();
    let error = wait(port.steam_preview(missing)).expect_err("missing profile");
    assert_eq!(error.kind, ServiceErrorKind::NotFound);
}

#[test]
fn the_preview_uses_the_gamescope_tabs_record() {
    let fixture = fixture_app().expect("fixture app");
    let port = AppLaunchOptions::for_fixture(&fixture);
    let record = crosshook_view_model::launch::options::GamescopeRecord {
        enabled: true,
        output_width: Some(1280),
        output_height: Some(720),
        ..Default::default()
    };
    let preview = wait(port.steam_preview(SteamPreviewRequest {
        gamescope: Some(record.clone()),
        ..request(None, None)
    }))
    .expect("preview");
    let profile = on_disk(&fixture, GAME);
    let launch = &profile.launch;
    let mut config = launch.gamescope.clone();
    record.apply_to(&mut config);
    let expected = fixture
        .app()
        .services()
        .launch
        .steam_launch_options_command(
            &launch.optimizations.enabled_option_ids,
            &launch.custom_env_vars,
            Some(&config),
            &launch.command_arguments.enabled_argument_ids,
            &launch.command_arguments.custom_args,
        )
        .expect("classic line");
    assert_eq!(preview.line, expected);
    assert!(preview.line.contains("gamescope"), "{}", preview.line);
    assert!(
        !launch.gamescope.enabled,
        "the saved profile has gamescope off"
    );
}
