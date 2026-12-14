//! Native ↔ Classic round trip of the profile TOML the M3 launch panels write
//! (YAN-905), next to the per-section byte-parity tests: the native
//! Gamescope, MangoHud, Optimizations, environment and command-argument
//! saves, then Classic's full profile editor save (`profile_load` →
//! `normalize_profile_for_edit` → `profile_save`, with the IPC JSON hop),
//! then a native reload and another native save. No key is lost, unknown keys
//! survive at every level, and each side's edit is the only change.

use crosshook_view_model::launch::options::{
    GamescopeFlag, GamescopeRecord, MangoHudRecord, OptimizationsRecord,
};

use super::*;
use crate::bridge::toml_parity::{assert_kept, leaves};

/// Unknown keys a newer build could have written, by table path.
const UNKNOWN: &[(&[&str], &str)] = &[
    (&[], "future_top_level"),
    (&["game"], "future_game_key"),
    (&["runtime"], "future_runtime_key"),
    (&["launch"], "future_launch_key"),
    (&["launch", "gamescope"], "future_gamescope_key"),
    (&["launch", "mangohud"], "future_mangohud_key"),
    (&["local_override", "game"], "future_override_key"),
    (&["future_table"], "nested"),
];

/// Adds every [`UNKNOWN`] key to the seed profile on disk.
fn seed_unknown_keys(fixture: &FixtureApp) {
    let mut table: toml::Table = toml_text(fixture, GAME).parse().expect("seed TOML");
    for (path, key) in UNKNOWN {
        let mut node = &mut table;
        for part in *path {
            node = node
                .entry((*part).to_owned())
                .or_insert_with(|| toml::Value::Table(toml::Table::new()))
                .as_table_mut()
                .expect("a table");
        }
        node.insert((*key).to_owned(), toml::Value::String("kept".to_owned()));
    }
    std::fs::write(profile_path(fixture, GAME), table.to_string()).expect("seeded");
}

fn job<R>(record: R, expected: Option<RevisionHash>) -> RecordSaveJob<R> {
    RecordSaveJob {
        origin: crosshook_app::WriteOrigin::new(1, 1),
        name: GAME.to_owned(),
        record,
        expected,
        keep_mine: false,
    }
}

/// What the native panels saved, to compare after the reload.
struct NativeRecords {
    gamescope: GamescopeRecord,
    mangohud: MangoHudRecord,
    optimizations: OptimizationsRecord,
    env_vars: EnvVarRecord,
}

/// The M3 panels' native section writes, through the production port.
fn native_saves(fixture: &FixtureApp, port: &AppLaunchOptions) -> NativeRecords {
    let load = wait(port.load_gamescope(GAME.to_owned())).expect("load gamescope");
    let gamescope = GamescopeRecord {
        enabled: true,
        ..load.record.clone()
    }
    .with_flag(GamescopeFlag::Fullscreen, true);
    let outcome = wait(port.save_gamescope(job(gamescope.clone(), Some(load.revision))));
    assert!(
        matches!(outcome, GamescopeSaveOutcome::Committed { .. }),
        "{outcome:?}"
    );

    let load = wait(port.load_mangohud(GAME.to_owned())).expect("load mangohud");
    let mangohud = MangoHudRecord {
        enabled: true,
        fps_limit: Some(90),
        ..load.record.clone()
    };
    let outcome = wait(port.save_mangohud(job(mangohud.clone(), Some(load.revision))));
    assert!(
        matches!(outcome, MangoHudSaveOutcome::Committed { .. }),
        "{outcome:?}"
    );

    let id = wait(port.optimization_catalog()).expect("catalog")[0]
        .id
        .clone();
    let load = wait(port.load_optimizations(GAME.to_owned())).expect("load optimizations");
    let optimizations = load.record.with_enabled(vec![id]);
    let outcome = wait(port.save_optimizations(job(optimizations.clone(), Some(load.revision))));
    assert!(
        matches!(outcome, OptimizationsSaveOutcome::Committed { .. }),
        "{outcome:?}"
    );

    let load = wait(port.load_environment(GAME.to_owned())).expect("load environment");
    let env_vars = record(&[("DXVK_HUD", "fps"), ("PROTON_LOG", "1")]);
    let outcome =
        wait(port.save_environment(save_job(load.base, env_vars.clone(), Some(load.revision))));
    assert!(
        matches!(outcome, EnvironmentSaveOutcome::Committed { .. }),
        "{outcome:?}"
    );

    save_command_arguments(fixture, &["-dx11", "-skipintro"]);
    NativeRecords {
        gamescope,
        mangohud,
        optimizations,
        env_vars,
    }
}

/// Classic's profile editor: load for edit, the JSON hop of the IPC
/// boundary, one edit, and `profile_save` through `ProfileWriter`.
fn classic_full_save(fixture: &FixtureApp, edit: fn(&mut GameProfile)) {
    let app = fixture.app().clone();
    run_on_app(fixture, async move {
        let services = app.services();
        let profile = services.profiles.load(GAME.to_owned()).await?;
        let mut profile = services.collections.apply_defaults(profile, None).await?;
        profile.clear_extra();
        let profile = crosshook_core::profile::normalize_profile_for_edit(profile);
        let json = serde_json::to_value(&profile).expect("profile_load JSON");
        let mut profile: GameProfile = serde_json::from_value(json).expect("profile_save JSON");
        edit(&mut profile);
        services.profiles.save(GAME.to_owned(), profile).await
    })
    .expect("profile_save");
}

#[test]
fn native_panel_saves_survive_a_classic_full_save_and_back() {
    let fixture = fixture_app().expect("fixture app");
    seed_unknown_keys(&fixture);
    let seeded = leaves(&toml_text(&fixture, GAME));
    let port = AppLaunchOptions::for_fixture(&fixture);

    let native = native_saves(&fixture, &port);
    let after_native = leaves(&toml_text(&fixture, GAME));
    for (path, key) in UNKNOWN {
        let dotted = path
            .iter()
            .copied()
            .chain(std::iter::once(*key))
            .collect::<Vec<_>>()
            .join(".");
        assert_eq!(
            after_native.get(&dotted),
            seeded.get(&dotted),
            "the native saves keep `{dotted}`"
        );
    }

    classic_full_save(&fixture, |profile| {
        profile.runtime.working_directory = "/games/synthetic".to_owned();
    });
    let after_classic = leaves(&toml_text(&fixture, GAME));
    assert_kept(
        &after_native,
        &after_classic,
        &[(
            "runtime.working_directory",
            toml::Value::String("/games/synthetic".to_owned()),
        )],
        "Classic's full save over the native panels",
    );

    // The native panels read back exactly what they wrote.
    let gamescope = wait(port.load_gamescope(GAME.to_owned())).expect("reload gamescope");
    assert_eq!(gamescope.record, native.gamescope);
    let mangohud = wait(port.load_mangohud(GAME.to_owned())).expect("reload mangohud");
    assert_eq!(mangohud.record, native.mangohud);
    let optimizations =
        wait(port.load_optimizations(GAME.to_owned())).expect("reload optimizations");
    assert_eq!(optimizations.record, native.optimizations);
    let environment = wait(port.load_environment(GAME.to_owned())).expect("reload environment");
    assert_eq!(environment.env_vars, native.env_vars);
    assert_eq!(
        on_disk(&fixture, GAME).launch.command_arguments.custom_args,
        ["-dx11", "-skipintro"]
    );

    // And a native save over Classic's file keeps Classic's edit and the rest.
    let load = wait(port.load_mangohud(GAME.to_owned())).expect("load mangohud");
    let outcome = wait(port.save_mangohud(job(
        MangoHudRecord {
            fps_limit: Some(60),
            ..load.record
        },
        Some(load.revision),
    )));
    assert!(
        matches!(outcome, MangoHudSaveOutcome::Committed { .. }),
        "{outcome:?}"
    );
    assert_kept(
        &after_classic,
        &leaves(&toml_text(&fixture, GAME)),
        &[("launch.mangohud.fps_limit", toml::Value::Integer(60))],
        "a native save over Classic's file",
    );
}
