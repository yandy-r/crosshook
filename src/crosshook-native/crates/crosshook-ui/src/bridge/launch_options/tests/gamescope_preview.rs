//! `preview_launch` parity after gamescope saves: a profile's game and
//! trainer gamescope written through Classic's command paths and through the
//! native ones preview the same launch, on the real fixture app.
//!
//! - **Classic**: `profile_save_gamescope_config` (`ProfileWriter::
//!   save_gamescope_config`) for the game config, then the Hero editor's
//!   draft autosave (`profile_save`, `ProfileWriter::save`) with
//!   `launch.trainer_gamescope` replaced by the shown config plus each edit
//!   (`GamescopeConfigPanel.onChange` over `resolveTrainerGamescopeForDisplay`).
//! - **Native**: the launch Gamescope sub-tab's section write, then the
//!   profile editor's draft save with the trainer config its panel edited.
//! - **Preview**: `LaunchService::preview` (what `preview_launch` runs) over
//!   the request the launch panel builds, for the full, game-only and
//!   trainer-only launches; the trainer-only one carries the trainer's
//!   gamescope arguments.

use crosshook_view_model::launch::options::{
    GamescopeEdit, GamescopeFlag, GamescopeNumber, GamescopeRecord, GamescopeText, ResolutionTarget,
};
use crosshook_view_model::launch::LaunchAction;
use crosshook_view_model::profile::editor::apply_draft;

use super::super::super::launch::{AppLaunch, DryRun};
use super::super::super::profile_editor::{
    load_for_edit, loaded, trainer_gamescope_display, AppProfileEditor, ProfileEditorPort as _,
};
use super::*;

const FPS: GamescopeText = GamescopeText::Number(GamescopeNumber::FrameRateLimit);

/// What one scenario writes: the game config the sub-tab saves, then the
/// trainer panel's edits (none: no trainer save).
struct Scenario {
    name: &'static str,
    game: fn(&GamescopeRecord) -> GamescopeRecord,
    trainer: Vec<GamescopeEdit>,
}

/// The game under gamescope: fullscreen, 720p internal, 60 fps.
fn game_on(record: &GamescopeRecord) -> GamescopeRecord {
    GamescopeRecord {
        enabled: true,
        frame_rate_limit: Some(60),
        ..record
            .with_resolution_preset(ResolutionTarget::Internal, "1280x720")
            .with_flag(GamescopeFlag::Fullscreen, true)
    }
}

/// The game config filled in but off.
fn game_off(record: &GamescopeRecord) -> GamescopeRecord {
    GamescopeRecord {
        enabled: false,
        ..game_on(record)
    }
}

/// Classic: the gamescope command, then the Hero draft autosave.
fn save_classic(fixture: &FixtureApp, scenario: &Scenario) {
    let writer = fixture.app().services().profiles.clone();
    let mut config = on_disk(fixture, GAME).launch.gamescope;
    (scenario.game)(&GamescopeRecord::from(&config)).apply_to(&mut config);
    let game_writer = writer.clone();
    run_on_app(fixture, async move {
        game_writer
            .save_gamescope_config(GAME.to_owned(), config)
            .await
    })
    .expect("profile_save_gamescope_config");
    if scenario.trainer.is_empty() {
        return;
    }
    let app = fixture.app().clone();
    let mut profile = run_on_app(fixture, async move {
        load_for_edit(&app, GAME.to_owned()).await
    })
    .expect("profile_load");
    for edit in &scenario.trainer {
        // `onChange({...displayConfig, <edit>})` replaces the trainer config.
        let mut shown = profile.launch.resolved_trainer_gamescope();
        GamescopeRecord::from(&shown)
            .apply(edit)
            .expect("the edit applies")
            .apply_to(&mut shown);
        profile.launch.trainer_gamescope = shown;
    }
    run_on_app(fixture, async move {
        writer.save(GAME.to_owned(), profile).await
    })
    .expect("profile_save");
}

/// Native: the Gamescope sub-tab's section write, then the editor's draft save.
fn save_native(fixture: &FixtureApp, scenario: &Scenario) {
    let port = AppLaunchOptions::for_fixture(fixture);
    let load = wait(port.load_gamescope(GAME.to_owned())).expect("load gamescope");
    let job = RecordSaveJob {
        origin: crosshook_app::WriteOrigin::new(1, 1),
        name: GAME.to_owned(),
        record: (scenario.game)(&load.record),
        expected: Some(load.revision),
        keep_mine: false,
    };
    let outcome = wait(port.save_gamescope(job));
    assert!(
        matches!(outcome, GamescopeSaveOutcome::Committed { .. }),
        "{outcome:?}"
    );
    if scenario.trainer.is_empty() {
        return;
    }
    let editor = AppProfileEditor::for_fixture(fixture);
    let opened = loaded(
        Some(GAME.to_owned()),
        wait(editor.load_profile(GAME.to_owned())).expect("editor load"),
    );
    let mut draft = opened.draft.clone();
    for edit in &scenario.trainer {
        // The panel's edit, as `SetTrainerGamescope` stores it in the draft.
        let shown = trainer_gamescope_display(&draft).config;
        draft.trainer.gamescope = shown.apply(edit).expect("the edit applies");
    }
    wait(editor.save(GAME.to_owned(), apply_draft(&opened.base.0, &draft))).expect("editor save");
}

/// The full, game-only and trainer-only previews of the profile on disk.
fn previews(fixture: &FixtureApp) -> Vec<DryRun> {
    let launch = AppLaunch::from_app(fixture.app().clone());
    [None, Some(LaunchAction::Game), Some(LaunchAction::Trainer)]
        .into_iter()
        .map(|action| wait(launch.dry_run(GAME.to_owned(), action)).expect("preview"))
        .collect()
}

/// Runs `scenario` both ways from the same seed; returns the trainer-only
/// preview after asserting every preview and the TOML match.
fn compare(scenario: &Scenario) -> DryRun {
    let fixture = fixture_app().expect("fixture app");
    let seed = std::fs::read(profile_path(&fixture, GAME)).expect("seed");

    save_classic(&fixture, scenario);
    let classic_toml = toml_text(&fixture, GAME);
    let classic = previews(&fixture);

    std::fs::write(profile_path(&fixture, GAME), &seed).expect("restore seed");
    save_native(&fixture, scenario);
    let native_toml = toml_text(&fixture, GAME);
    let native = previews(&fixture);

    assert_eq!(
        native_toml, classic_toml,
        "{}: the same TOML",
        scenario.name
    );
    for (index, (native, classic)) in native.iter().zip(&classic).enumerate() {
        assert_eq!(native, classic, "{}: preview {index}", scenario.name);
    }
    native.into_iter().nth(2).expect("trainer-only preview")
}

/// The gamescope wrapper of a preview's command.
fn gamescope_args(preview: &DryRun) -> String {
    let command = preview
        .preview
        .effective_command
        .clone()
        .unwrap_or_default();
    let start = command
        .find("gamescope")
        .unwrap_or_else(|| panic!("no gamescope in {command:?}"));
    let end = command[start..]
        .find(" -- ")
        .map_or(command.len(), |end| start + end);
    command[start..end].to_owned()
}

#[test]
fn a_derived_trainer_config_previews_the_same_both_ways() {
    let trainer = compare(&Scenario {
        name: "derived",
        game: game_on,
        trainer: Vec::new(),
    });
    let args = gamescope_args(&trainer);
    assert!(args.contains("-r 60") && args.contains("-w 1280"), "{args}");
    assert!(!args.contains(" -f"), "the trainer runs windowed: {args}");

    // Switching the derived config off writes it switched off; it is
    // generated again, and both paths still preview it.
    let switched = compare(&Scenario {
        name: "derived, switched off",
        game: game_on,
        trainer: vec![GamescopeEdit::Enabled(false)],
    });
    assert_eq!(gamescope_args(&switched), args);
}

#[test]
fn an_edited_derived_config_previews_the_same_both_ways() {
    let trainer = compare(&Scenario {
        name: "materialized",
        game: game_on,
        trainer: vec![
            GamescopeEdit::Text(FPS, "30".to_owned()),
            GamescopeEdit::Flag(GamescopeFlag::Hdr, true),
        ],
    });
    let args = gamescope_args(&trainer);
    assert!(args.contains("-r 30") && args.contains("-w 1280"), "{args}");
    assert!(args.contains("--hdr-enabled"), "{args}");
    assert!(!args.contains(" -f"), "{args}");
}

#[test]
fn an_explicit_trainer_override_previews_the_same_both_ways() {
    let trainer = compare(&Scenario {
        name: "explicit",
        game: game_off,
        trainer: vec![
            GamescopeEdit::Enabled(true),
            GamescopeEdit::ResolutionPreset(ResolutionTarget::Output, "2560x1440".to_owned()),
            GamescopeEdit::Flag(GamescopeFlag::Borderless, true),
        ],
    });
    let args = gamescope_args(&trainer);
    assert!(args.contains("-W 2560") && args.contains("-b"), "{args}");
    assert!(!args.contains("-r 60"), "nothing from the game: {args}");
}
