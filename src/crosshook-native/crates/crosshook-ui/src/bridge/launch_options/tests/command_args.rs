//! The Command Arguments section save against the real `ProfileWriter`: the
//! round trip, the revision check, and byte parity with Classic's
//! `profile_save_command_arguments`.

use crosshook_view_model::launch::options::{CommandArgEntry, CommandArgs};
use crosshook_view_model::launch::LaunchMethod;

use super::*;

/// The first catalog entry the Proton launch method accepts.
fn proton_entry(port: &AppLaunchOptions) -> CommandArgEntry {
    wait(port.command_argument_catalog())
        .expect("catalog")
        .into_iter()
        .find(|entry| entry.applicable_methods.iter().any(|m| m == "proton_run"))
        .expect("a proton_run argument in the catalog")
}

fn args(ids: &[&str], custom: &[&str]) -> CommandArgs {
    CommandArgs {
        enabled_argument_ids: ids.iter().map(|id| (*id).to_owned()).collect(),
        custom_args: custom.iter().map(|arg| (*arg).to_owned()).collect(),
    }
}

fn args_job(args: CommandArgs, expected: Option<RevisionHash>) -> CommandArgsSaveJob {
    CommandArgsSaveJob {
        origin: crosshook_app::WriteOrigin::new(1, 1),
        name: GAME.to_owned(),
        args,
        method: LaunchMethod::ProtonRun,
        expected,
        keep_mine: false,
    }
}

#[test]
fn the_catalog_matches_the_catalog_service() {
    let fixture = fixture_app().expect("fixture app");
    let port = AppLaunchOptions::for_fixture(&fixture);
    let entries = wait(port.command_argument_catalog()).expect("catalog");
    let ids: Vec<String> = entries.iter().map(|entry| entry.id.clone()).collect();
    let service = run_on_app(&fixture, async {
        crosshook_app::services::catalog::CatalogService
            .command_argument_catalog()
            .await
    });
    let expected: Vec<String> = service.entries.into_iter().map(|e| e.id).collect();
    assert!(!ids.is_empty());
    assert_eq!(ids, expected, "catalog order is kept");
}

#[test]
fn a_command_arguments_round_trip_writes_only_its_section() {
    let fixture = fixture_app().expect("fixture app");
    let port = AppLaunchOptions::for_fixture(&fixture);
    let entry = proton_entry(&port);
    let load = wait(port.load_command_arguments(GAME.to_owned())).expect("load");
    assert_eq!(load.args, CommandArgs::default());
    assert_eq!(load.revision, command_args_revision(&load.base, &load.args));
    let before = on_disk(&fixture, GAME);

    let saved = args(&[&entry.id], &["-windowed", "--nolauncher"]);
    let predicted = command_args_revision(&load.base, &saved);
    let outcome =
        wait(port.save_command_arguments(args_job(saved.clone(), Some(load.revision.clone()))));
    let CommandArgsSaveOutcome::Committed { loaded, revision } = outcome else {
        panic!("the command arguments save committed: {outcome:?}");
    };
    assert_eq!(loaded.args, saved);
    assert_eq!(
        revision, predicted,
        "the predicted revision is the committed one"
    );
    let disk = on_disk(&fixture, GAME);
    assert_eq!(
        disk.launch.command_arguments.enabled_argument_ids,
        [entry.id]
    );
    assert_eq!(
        disk.launch.command_arguments.custom_args,
        ["-windowed", "--nolauncher"]
    );
    assert_eq!(disk.launch.custom_env_vars, before.launch.custom_env_vars);
    assert_eq!(disk.game, before.game, "other sections are untouched");
}

#[test]
fn a_stale_command_arguments_revision_writes_nothing_until_keep_mine() {
    let fixture = fixture_app().expect("fixture app");
    let port = AppLaunchOptions::for_fixture(&fixture);
    let load = wait(port.load_command_arguments(GAME.to_owned())).expect("load");
    classic_environment_save(&fixture, record(&[("DXVK_ASYNC", "1")]));
    let newer = toml_text(&fixture, GAME);

    let mine = args(&[], &["-dx11"]);
    let outcome =
        wait(port.save_command_arguments(args_job(mine.clone(), Some(load.revision.clone()))));
    assert!(
        matches!(outcome, CommandArgsSaveOutcome::ChangedOnDisk { .. }),
        "{outcome:?}"
    );
    assert_eq!(toml_text(&fixture, GAME), newer, "nothing was written");

    let mut keep_mine = args_job(mine.clone(), Some(load.revision));
    keep_mine.keep_mine = true;
    let outcome = wait(port.save_command_arguments(keep_mine));
    assert!(
        matches!(outcome, CommandArgsSaveOutcome::Committed { .. }),
        "{outcome:?}"
    );
    let disk = on_disk(&fixture, GAME);
    assert_eq!(disk.launch.command_arguments.custom_args, ["-dx11"]);
    assert_eq!(
        disk.launch.custom_env_vars,
        record(&[("DXVK_ASYNC", "1")]),
        "the newer file keeps its environment"
    );
}

#[test]
fn an_unknown_argument_id_fails_validation_without_writing() {
    let fixture = fixture_app().expect("fixture app");
    let port = AppLaunchOptions::for_fixture(&fixture);
    let load = wait(port.load_command_arguments(GAME.to_owned())).expect("load");
    let before = toml_text(&fixture, GAME);
    let outcome = wait(port.save_command_arguments(args_job(
        args(&["not-a-real-argument"], &[]),
        Some(load.revision),
    )));
    assert!(
        matches!(outcome, CommandArgsSaveOutcome::Failed(_)),
        "{outcome:?}"
    );
    assert_eq!(toml_text(&fixture, GAME), before, "nothing was written");
}

#[test]
fn a_command_arguments_save_is_byte_identical_to_classic() {
    let fixture = fixture_app().expect("fixture app");
    let seed = std::fs::read(profile_path(&fixture, GAME)).expect("seed");
    let port = AppLaunchOptions::for_fixture(&fixture);
    let entry = proton_entry(&port);
    let load = wait(port.load_command_arguments(GAME.to_owned())).expect("load");
    let saved = args(&[&entry.id], &["-windowed"]);
    let outcome = wait(port.save_command_arguments(args_job(saved.clone(), Some(load.revision))));
    assert!(
        matches!(outcome, CommandArgsSaveOutcome::Committed { .. }),
        "{outcome:?}"
    );
    let native = std::fs::read(profile_path(&fixture, GAME)).expect("native bytes");

    // Classic: `profile_save_command_arguments(name, payload, method)`.
    std::fs::write(profile_path(&fixture, GAME), &seed).expect("restore seed");
    let writer = fixture.app().services().profiles.clone();
    let payload = CommandArgumentsPayload {
        enabled_argument_ids: saved.enabled_argument_ids,
        custom_args: saved.custom_args,
    };
    run_on_app(&fixture, async move {
        writer
            .save_command_arguments(GAME.to_owned(), payload, Some("proton_run".to_owned()))
            .await
    })
    .expect("classic save");
    let classic = std::fs::read(profile_path(&fixture, GAME)).expect("classic bytes");
    assert_eq!(
        String::from_utf8_lossy(&native),
        String::from_utf8_lossy(&classic),
        "the native command arguments save writes what Classic writes"
    );
}

#[test]
fn padded_tokens_round_trip_to_the_predicted_revision() {
    let fixture = fixture_app().expect("fixture app");
    let port = AppLaunchOptions::for_fixture(&fixture);
    let load = wait(port.load_command_arguments(GAME.to_owned())).expect("load");
    // The tab normalizes before it writes; the writer stores the same.
    let saved = args(&[], &[" -windowed "]).normalized_for_save(None);
    assert_eq!(saved.custom_args, ["-windowed"]);
    let predicted = command_args_revision(&load.base, &saved);
    let outcome = wait(port.save_command_arguments(args_job(saved, Some(load.revision))));
    let CommandArgsSaveOutcome::Committed { revision, loaded } = outcome else {
        panic!("committed: {outcome:?}");
    };
    assert_eq!(revision, predicted);
    assert_eq!(loaded.args.custom_args, ["-windowed"]);
}

#[test]
fn a_deleted_profile_fails_the_section_save_even_with_keep_mine() {
    let fixture = fixture_app().expect("fixture app");
    let port = AppLaunchOptions::for_fixture(&fixture);
    let load = wait(port.load_command_arguments(GAME.to_owned())).expect("load");
    let writer = fixture.app().services().profiles.clone();
    run_on_app(
        &fixture,
        async move { writer.delete(GAME.to_owned()).await },
    )
    .expect("deleted");
    for keep_mine in [false, true] {
        let mut job = args_job(args(&[], &["-dx11"]), Some(load.revision.clone()));
        job.keep_mine = keep_mine;
        let error = match wait(port.save_command_arguments(job)) {
            CommandArgsSaveOutcome::Failed(error) => error,
            outcome => panic!("a deleted profile fails the save: {outcome:?}"),
        };
        assert_eq!(
            error.kind,
            ServiceErrorKind::NotFound,
            "keep_mine={keep_mine}"
        );
        assert!(
            !profile_path(&fixture, GAME).exists(),
            "nothing was written"
        );
    }
}

#[test]
fn without_a_revision_the_section_goes_onto_the_file_as_it_is() {
    let fixture = fixture_app().expect("fixture app");
    let port = AppLaunchOptions::for_fixture(&fixture);
    classic_environment_save(&fixture, record(&[("DXVK_ASYNC", "1")]));
    let outcome = wait(port.save_command_arguments(args_job(args(&[], &["-dx11"]), None)));
    assert!(
        matches!(outcome, CommandArgsSaveOutcome::Committed { .. }),
        "{outcome:?}"
    );
    let disk = on_disk(&fixture, GAME);
    assert_eq!(disk.launch.command_arguments.custom_args, ["-dx11"]);
    assert_eq!(disk.launch.custom_env_vars, record(&[("DXVK_ASYNC", "1")]));
}

#[test]
fn concurrent_environment_and_argument_saves_both_land() {
    let fixture = fixture_app().expect("fixture app");
    let port = AppLaunchOptions::for_fixture(&fixture);
    for round in 0..8 {
        let env_load = wait(port.load_environment(GAME.to_owned())).expect("env load");
        let env = record(&[("ROUND", &round.to_string())]);
        let token = format!("-round{round}");
        // Both start before either is awaited, as two tabs' autosaves do.
        let env_save = port.save_environment(save_job(env_load.base, env.clone(), None));
        let args_save = port.save_command_arguments(args_job(args(&[], &[&token]), None));
        let (env_outcome, args_outcome) = (wait(env_save), wait(args_save));
        assert!(
            matches!(env_outcome, EnvironmentSaveOutcome::Committed { .. }),
            "{env_outcome:?}"
        );
        assert!(
            matches!(args_outcome, CommandArgsSaveOutcome::Committed { .. }),
            "{args_outcome:?}"
        );
        let disk = on_disk(&fixture, GAME);
        assert_eq!(disk.launch.custom_env_vars, env, "round {round}");
        assert_eq!(
            disk.launch.command_arguments.custom_args,
            [token],
            "round {round}: the argument save is not overwritten"
        );
    }
}
