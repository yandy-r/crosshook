//! The production launch-options port against the real services on the
//! fixture stores (no network, no host tools): the offline readiness report,
//! trainer hash verification, and the environment record's autosave through
//! `ProfileWriter` with the revision check.
//!
//! Test driver: fixture files and waiting on the app runtime from test
//! threads, never a UI thread.
#![allow(clippy::disallowed_methods)]

use std::time::{Duration, Instant};

use crosshook_app::services::profiles::CommandArgumentsPayload;
use crosshook_core::profile::GameProfile;
use crosshook_view_model::launch::options::{EnvVarRecord, OfflineSeverity};
use crosshook_view_model::profile::autosave::RevisionHash;
use crosshook_view_model::ServiceErrorKind;
use sha2::{Digest as _, Sha256};

use super::super::fixture::{fixture_app, FixtureApp};
use super::super::profile_editor::ProfileBase;
use super::super::profile_write::revision_of;
use super::*;

const GAME: &str = "bench-game-0000";

/// Polls a port future while the fixture app's runtime does the work.
fn wait<T>(future: LocalFuture<T>) -> T {
    let mut future = future;
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let std::task::Poll::Ready(value) = std::future::Future::poll(future.as_mut(), &mut cx) {
            return value;
        }
        assert!(Instant::now() < deadline, "port future did not finish");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Runs `work` on the fixture's runtime and waits for it from the test thread.
fn run_on_app<T: Send + 'static>(
    fixture: &FixtureApp,
    work: impl std::future::Future<Output = T> + Send + 'static,
) -> T {
    let (tx, rx) = std::sync::mpsc::channel();
    drop(fixture.app().spawn(async move {
        let _ = tx.send(work.await);
    }));
    rx.recv_timeout(Duration::from_secs(10))
        .expect("app work finished")
}

fn profile_path(fixture: &FixtureApp, name: &str) -> std::path::PathBuf {
    fixture
        .root()
        .join("config/crosshook/profiles")
        .join(format!("{name}.toml"))
}

/// The TOML text of `name` as written.
fn toml_text(fixture: &FixtureApp, name: &str) -> String {
    std::fs::read_to_string(profile_path(fixture, name)).expect("profile TOML")
}

/// `name` as the store reads it back from disk.
fn on_disk(fixture: &FixtureApp, name: &str) -> GameProfile {
    fixture
        .app()
        .stores()
        .profiles
        .load(name)
        .expect("profile on disk")
}

fn record(pairs: &[(&str, &str)]) -> EnvVarRecord {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}

/// Another CrossHook surface saving `custom_args` through the writer, between
/// the tab's load and its save.
fn save_command_arguments(fixture: &FixtureApp, custom_args: &[&str]) {
    let writer = fixture.app().services().profiles.clone();
    let payload = CommandArgumentsPayload {
        enabled_argument_ids: Vec::new(),
        custom_args: custom_args.iter().map(|arg| (*arg).to_owned()).collect(),
    };
    run_on_app(fixture, async move {
        writer
            .save_command_arguments(GAME.to_owned(), payload, None)
            .await
    })
    .expect("command arguments saved");
}

fn save_job(
    base: ProfileBase,
    env_vars: EnvVarRecord,
    expected: Option<RevisionHash>,
) -> EnvironmentSaveJob {
    EnvironmentSaveJob {
        origin: crosshook_app::WriteOrigin::new(1, 1),
        name: GAME.to_owned(),
        base,
        env_vars,
        expected,
        keep_mine: false,
    }
}

#[test]
fn offline_readiness_reports_the_profile_checks_and_a_missing_profile() {
    let fixture = fixture_app().expect("fixture app");
    let port = AppLaunchOptions::for_fixture(&fixture);

    // The fixture profile's trainer and game files do not exist, so the
    // report is unconfigured and says why.
    let report = wait(port.offline_readiness(GAME.to_owned())).expect("report");
    assert_eq!(report.profile_name, GAME);
    assert_eq!(
        report.trainer_type,
        on_disk(&fixture, GAME).trainer.trainer_type
    );
    assert_eq!(report.readiness_state, "unconfigured");
    assert!(report
        .blocking_reasons
        .contains(&"Trainer executable missing".to_owned()));
    assert!(!report.checked_at.is_empty());
    let trainer = report
        .checks
        .iter()
        .find(|check| check.field == "trainer_present")
        .expect("trainer check");
    assert_eq!(trainer.severity, OfflineSeverity::Warning);
    assert_eq!(trainer.path, None);
    assert_eq!(
        trainer.remediation.as_deref(),
        Some("Set a valid trainer path in the profile.")
    );

    let error =
        wait(port.offline_readiness("no-such-profile".to_owned())).expect_err("a missing profile");
    assert_eq!(error.kind, ServiceErrorKind::NotFound);
}

#[test]
fn verify_trainer_hash_hashes_the_file_then_serves_the_cache() {
    let fixture = fixture_app().expect("fixture app");
    let port = AppLaunchOptions::for_fixture(&fixture);
    // The profile's trainer path points into the fixture's own data
    // directory; put the trainer there.
    let trainer = on_disk(&fixture, GAME).trainer.path;
    let bytes = b"MZ not a real trainer, but hashable".as_slice();
    std::fs::create_dir_all(std::path::Path::new(&trainer).parent().expect("parent"))
        .expect("trainer directory");
    std::fs::write(&trainer, bytes).expect("trainer file");

    let first = wait(port.verify_trainer_hash(GAME.to_owned())).expect("hash");
    assert_eq!(first.hash, format!("{:x}", Sha256::digest(bytes)));
    assert!(!first.from_cache, "the first check reads the file");
    assert_eq!(first.file_size, u64::try_from(bytes.len()).expect("size"));

    let second = wait(port.verify_trainer_hash(GAME.to_owned())).expect("hash");
    assert_eq!(second.hash, first.hash);
    assert!(
        second.from_cache,
        "an unchanged file is served from the cache"
    );
    assert_eq!(second.file_size, first.file_size);
}

#[test]
fn verify_trainer_hash_rejects_an_empty_trainer_path() {
    let fixture = fixture_app().expect("fixture app");
    let port = AppLaunchOptions::for_fixture(&fixture);
    let mut profile = on_disk(&fixture, GAME);
    profile.trainer.path = String::new();
    let writer = fixture.app().services().profiles.clone();
    run_on_app(&fixture, async move {
        writer.save("no-trainer".to_owned(), profile).await
    })
    .expect("profile saved");

    let error =
        wait(port.verify_trainer_hash("no-trainer".to_owned())).expect_err("an empty trainer path");
    assert_eq!(
        error.kind,
        ServiceErrorKind::Validation {
            field: "trainer_path"
        }
    );
}

#[test]
fn environment_round_trip_writes_the_record_to_the_profile_toml() {
    let fixture = fixture_app().expect("fixture app");
    let port = AppLaunchOptions::for_fixture(&fixture);
    let load = wait(port.load_environment(GAME.to_owned())).expect("load");
    assert!(
        load.env_vars.is_empty(),
        "the fixture profile has no variables"
    );
    assert_eq!(
        load.revision,
        environment_revision(&load.base, &load.env_vars)
    );

    let first = record(&[("DXVK_ASYNC", "1"), ("MANGOHUD", "1")]);
    let committed = wait(port.save_environment(save_job(
        load.base.clone(),
        first.clone(),
        Some(load.revision.clone()),
    )));
    let EnvironmentSaveOutcome::Committed { loaded, revision } = committed else {
        panic!("the environment save committed: {committed:?}");
    };
    assert_eq!(loaded.env_vars, first);
    assert_eq!(loaded.revision, revision);
    let text = toml_text(&fixture, GAME);
    assert!(text.contains("[launch.custom_env_vars]"), "{text}");
    assert!(text.contains("DXVK_ASYNC = \"1\""), "{text}");
    assert!(text.contains("MANGOHUD = \"1\""), "{text}");
    assert_eq!(on_disk(&fixture, GAME).launch.custom_env_vars, first);

    // Replacing the record drops the removed variable from the TOML.
    let second = record(&[("DXVK_ASYNC", "0"), ("PROTON_LOG", "1")]);
    let outcome = wait(port.save_environment(save_job(
        loaded.base.clone(),
        second.clone(),
        Some(loaded.revision.clone()),
    )));
    assert!(
        matches!(outcome, EnvironmentSaveOutcome::Committed { .. }),
        "{outcome:?}"
    );
    let text = toml_text(&fixture, GAME);
    assert!(!text.contains("MANGOHUD"), "{text}");
    assert!(text.contains("DXVK_ASYNC = \"0\""), "{text}");
    assert!(text.contains("PROTON_LOG = \"1\""), "{text}");
    assert_eq!(on_disk(&fixture, GAME).launch.custom_env_vars, second);
}

#[test]
fn a_section_saved_between_load_and_save_survives_the_environment_write() {
    let fixture = fixture_app().expect("fixture app");
    let port = AppLaunchOptions::for_fixture(&fixture);
    let load = wait(port.load_environment(GAME.to_owned())).expect("load");

    save_command_arguments(&fixture, &["-windowed"]);
    assert_eq!(
        on_disk(&fixture, GAME).launch.command_arguments.custom_args,
        ["-windowed"]
    );

    // With no revision to check, the record goes onto the file as it is now.
    let env = record(&[("DXVK_ASYNC", "1")]);
    let outcome = wait(port.save_environment(save_job(load.base, env.clone(), None)));
    assert!(
        matches!(outcome, EnvironmentSaveOutcome::Committed { .. }),
        "{outcome:?}"
    );
    let disk = on_disk(&fixture, GAME);
    assert_eq!(disk.launch.custom_env_vars, env);
    assert_eq!(
        disk.launch.command_arguments.custom_args,
        ["-windowed"],
        "the concurrent section save survives"
    );
}

#[test]
fn a_stale_revision_writes_nothing_and_keep_mine_writes_onto_the_newer_file() {
    let fixture = fixture_app().expect("fixture app");
    let port = AppLaunchOptions::for_fixture(&fixture);
    let load = wait(port.load_environment(GAME.to_owned())).expect("load");

    save_command_arguments(&fixture, &["-windowed"]);
    let newer = toml_text(&fixture, GAME);

    let env = record(&[("DXVK_ASYNC", "1")]);
    let outcome = wait(port.save_environment(save_job(
        load.base.clone(),
        env.clone(),
        Some(load.revision.clone()),
    )));
    let EnvironmentSaveOutcome::ChangedOnDisk { revision } = outcome else {
        panic!("the stale save was refused: {outcome:?}");
    };
    assert_ne!(revision, load.revision);
    assert_eq!(toml_text(&fixture, GAME), newer, "nothing was written");
    assert!(on_disk(&fixture, GAME).launch.custom_env_vars.is_empty());

    let mut keep_mine = save_job(load.base, env.clone(), Some(load.revision));
    keep_mine.keep_mine = true;
    let outcome = wait(port.save_environment(keep_mine));
    let EnvironmentSaveOutcome::Committed { loaded, revision } = outcome else {
        panic!("keep-mine committed: {outcome:?}");
    };
    assert_eq!(loaded.env_vars, env);
    assert_eq!(revision, environment_revision(&loaded.base, &env));
    let disk = on_disk(&fixture, GAME);
    assert_eq!(disk.launch.custom_env_vars, env);
    assert_eq!(
        disk.launch.command_arguments.custom_args,
        ["-windowed"],
        "the newer file keeps its other field"
    );
}

#[test]
fn the_predicted_revision_is_the_committed_one() {
    let fixture = fixture_app().expect("fixture app");
    let port = AppLaunchOptions::for_fixture(&fixture);
    let load = wait(port.load_environment(GAME.to_owned())).expect("load");
    let env = record(&[("DXVK_ASYNC", "1"), ("MANGOHUD", "1")]);

    // What the autosave machine predicts from its own base and record ...
    let predicted = environment_revision(&load.base, &env);
    assert_ne!(predicted, load.revision, "an edit changes the revision");
    let outcome = wait(port.save_environment(save_job(load.base, env, Some(load.revision))));
    let EnvironmentSaveOutcome::Committed { revision, .. } = outcome else {
        panic!("the environment save committed: {outcome:?}");
    };
    // ... is what the file hashes to afterwards, so the echo of this write
    // is recognised as its own.
    assert_eq!(revision, predicted);
    let reloaded = wait(port.load_environment(GAME.to_owned())).expect("reload");
    assert_eq!(reloaded.revision, predicted);
}

#[test]
fn keep_mine_saves_a_deleted_profile_again_from_the_base() {
    let fixture = fixture_app().expect("fixture app");
    let port = AppLaunchOptions::for_fixture(&fixture);
    let load = wait(port.load_environment(GAME.to_owned())).expect("load");
    let writer = fixture.app().services().profiles.clone();
    run_on_app(
        &fixture,
        async move { writer.delete(GAME.to_owned()).await },
    )
    .expect("deleted");
    let env = record(&[("DXVK_ASYNC", "1")]);

    let error = match wait(port.save_environment(save_job(
        load.base.clone(),
        env.clone(),
        Some(load.revision.clone()),
    ))) {
        EnvironmentSaveOutcome::Failed(error) => error,
        outcome => panic!("a deleted profile fails the save: {outcome:?}"),
    };
    assert_eq!(error.kind, ServiceErrorKind::NotFound);
    assert!(
        !profile_path(&fixture, GAME).exists(),
        "nothing was written"
    );

    let mut keep_mine = save_job(load.base, env.clone(), Some(load.revision));
    keep_mine.keep_mine = true;
    let outcome = wait(port.save_environment(keep_mine));
    assert!(
        matches!(outcome, EnvironmentSaveOutcome::Committed { .. }),
        "{outcome:?}"
    );
    assert_eq!(on_disk(&fixture, GAME).launch.custom_env_vars, env);
}

#[test]
fn a_blank_name_fails_validation_without_writing() {
    let fixture = fixture_app().expect("fixture app");
    let port = AppLaunchOptions::for_fixture(&fixture);
    let load = wait(port.load_environment(GAME.to_owned())).expect("load");
    let before = toml_text(&fixture, GAME);
    let names_before = fixture.app().stores().profiles.list().expect("list");

    let mut job = save_job(load.base, record(&[("DXVK_ASYNC", "1")]), None);
    job.name = "  ".to_owned();
    job.keep_mine = true;
    let error = match wait(port.save_environment(job)) {
        EnvironmentSaveOutcome::Failed(error) => error,
        outcome => panic!("a blank name fails the save: {outcome:?}"),
    };
    assert_eq!(
        error.kind,
        ServiceErrorKind::Validation { field: "profile" }
    );
    assert_eq!(toml_text(&fixture, GAME), before, "nothing was written");
    assert_eq!(
        fixture.app().stores().profiles.list().expect("list"),
        names_before
    );
}

#[test]
fn apply_env_vars_replaces_only_the_record() {
    let mut profile = GameProfile::default();
    profile.game.name = "Quest".to_owned();
    let original = record(&[("OLD", "1")]);
    profile.launch.custom_env_vars = original.clone();
    let base = ProfileBase(profile);
    let env = record(&[("DXVK_ASYNC", "1"), ("MANGOHUD", "1")]);

    let saved = apply_env_vars(&base.0, &env);
    assert_eq!(saved.launch.custom_env_vars, env);
    assert_eq!(saved.game.name, "Quest");
    assert_eq!(
        base.0.launch.custom_env_vars, original,
        "the base is untouched"
    );
    assert_eq!(
        environment_revision(&base, &original),
        revision_of(base.0.clone()),
        "the loaded record hashes to the loaded revision"
    );
    assert_ne!(
        environment_revision(&base, &env),
        revision_of(base.0.clone())
    );
}

/// Classic's environment save (`useLaunchEnvironmentAutosave`): load the profile
/// for edit, replace `launch.custom_env_vars`, save through `ProfileWriter`.
fn classic_environment_save(fixture: &FixtureApp, env_vars: EnvVarRecord) {
    let app = fixture.app().clone();
    run_on_app(fixture, async move {
        let services = app.services();
        let profile = services.profiles.load(GAME.to_owned()).await?;
        let mut profile = services.collections.apply_defaults(profile, None).await?;
        profile.clear_extra();
        let mut profile = crosshook_core::profile::normalize_profile_for_edit(profile);
        profile.launch.custom_env_vars = env_vars;
        services.profiles.save(GAME.to_owned(), profile).await
    })
    .expect("classic save");
}

#[test]
fn an_environment_save_is_byte_identical_to_classic() {
    let fixture = fixture_app().expect("fixture app");
    let seed = std::fs::read(profile_path(&fixture, GAME)).expect("seed");
    let port = AppLaunchOptions::for_fixture(&fixture);
    let load = wait(port.load_environment(GAME.to_owned())).expect("load");
    let vars = record(&[
        ("DXVK_HUD", "fps"),
        ("PROTON_LOG", "1"),
        ("WINEDEBUG", "-all"),
    ]);
    let outcome =
        wait(port.save_environment(save_job(load.base, vars.clone(), Some(load.revision))));
    assert!(
        matches!(outcome, EnvironmentSaveOutcome::Committed { .. }),
        "{outcome:?}"
    );
    let native = std::fs::read(profile_path(&fixture, GAME)).expect("native bytes");

    std::fs::write(profile_path(&fixture, GAME), &seed).expect("restore seed");
    classic_environment_save(&fixture, vars);
    let classic = std::fs::read(profile_path(&fixture, GAME)).expect("classic bytes");
    assert_eq!(
        String::from_utf8_lossy(&native),
        String::from_utf8_lossy(&classic),
        "the native environment save writes what Classic writes"
    );
}

mod classic_roundtrip;
mod command_args;
mod concurrent_save;
mod gamescope;
mod gamescope_preview;
mod mangohud;
mod optimizations;
mod protondb;
mod restore;
mod steam;
