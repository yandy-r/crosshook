//! Real `InstallService` over the fake Proton: validation, the default
//! prefix, an instant installer (logs, then the reviewable result with the
//! generated profile), a failing installer, and a cancelled one.
//!
//! Installers run in a [`private_prefix`] under the fixture root, never in the
//! default prefix root: that root is the user's real data directory, shared by
//! every test process, and a cancelled run sweeps every process using its
//! prefix, so concurrent test processes would kill each other's installers.

use std::path::PathBuf;

use crosshook_view_model::install::{
    InstallGameForm, InstallStartError, InstallValidationError, InstallValidationOutcome,
};
use crosshook_view_model::ServiceErrorKind;

use super::InstantFiles;
use crate::bridge::call::EventSource as _;
use crate::bridge::{AppInstall, InstallPort, InstallerUpdate};
use crate::testing::{fixture_app, fixture_session, FixtureApp};

fn form(files: &InstantFiles, prefix: &std::path::Path) -> InstallGameForm {
    InstallGameForm {
        profile_name: "instant-game".to_owned(),
        display_name: "Instant Game".to_owned(),
        installer_path: files.exe.display().to_string(),
        proton_path: files.proton.display().to_string(),
        prefix_path: prefix.display().to_string(),
        ..InstallGameForm::default()
    }
}

/// A prefix for `name` that only this test's fixture uses. It does not exist
/// yet; the service creates it.
fn private_prefix(fixture: &FixtureApp, name: &str) -> PathBuf {
    fixture.root().join("prefixes").join(name)
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("test runtime")
}

#[test]
fn validate_reports_a_missing_installer_and_the_default_prefix_slugs_the_name() {
    let fixture = fixture_app().expect("fixture app");
    let session = fixture_session(&fixture);
    let port = AppInstall::new(&session);
    let rt = runtime();
    let prefix = rt.block_on(port.resolve_default_prefix("My Game!".to_owned()));
    let prefix = prefix.expect("the default prefix resolves");
    assert!(prefix.ends_with("my-game"), "{prefix}");

    let files = InstantFiles::new(0);
    let mut request = form(&files, PathBuf::from(&prefix).as_path());
    request.installer_path = files
        .exe
        .with_file_name("Missing.exe")
        .display()
        .to_string();
    let outcome = rt.block_on(port.validate(request));
    assert_eq!(
        outcome,
        InstallValidationOutcome::Invalid(InstallValidationError::InstallerPathMissing)
    );
    let outcome = rt.block_on(port.validate(form(&files, PathBuf::from(&prefix).as_path())));
    assert_eq!(outcome, InstallValidationOutcome::Passed);
}

#[test]
fn an_instant_installer_streams_its_output_then_the_reviewable_result() {
    let fixture = fixture_app().expect("fixture app");
    let session = fixture_session(&fixture);
    let port = AppInstall::new(&session);
    let files = InstantFiles::named("Setup.exe", 0);
    let rt = runtime();
    let prefix = private_prefix(&fixture, "instant-game");
    let started = rt
        .block_on(port.start(form(&files, &prefix)))
        .unwrap_or_else(|error| panic!("install starts: {error:?}"));
    let started_run_id = started.run_id.clone();
    let mut feed = started.feed;
    let mut updates = Vec::new();
    rt.block_on(async {
        while let Some(update) = feed.next().await {
            updates.push(update);
        }
    });

    assert!(updates.iter().all(|update| match update {
        InstallerUpdate::Log { run_id, .. } | InstallerUpdate::Finished { run_id, .. } => {
            *run_id == started_run_id
        }
    }));
    let terminal: Vec<_> = updates
        .iter()
        .filter(|update| matches!(update, InstallerUpdate::Finished { .. }))
        .collect();
    assert_eq!(terminal.len(), 1, "exactly one Finished");
    let finished = updates
        .iter()
        .position(|update| matches!(update, InstallerUpdate::Finished { .. }))
        .expect("Finished position");
    assert!(
        updates[..finished]
            .iter()
            .all(|update| matches!(update, InstallerUpdate::Log { .. })),
        "every log precedes Finished"
    );
    let Some(InstallerUpdate::Finished {
        completion: Some(Ok(installed)),
        ..
    }) = updates.last()
    else {
        panic!("the run ends with its result: {:?}", updates.last());
    };
    assert!(installed.result.succeeded);
    assert!(installed.result.needs_executable_confirmation);
    assert_eq!(installed.result.profile_name, "instant-game");
    assert!(!installed.result.helper_log_path.is_empty());
    // The generated profile is the review's: the request's runtime and name.
    assert_eq!(installed.profile.0.launch.method, "proton_run");
    assert_eq!(installed.profile.0.game.name, "Instant Game");
    assert!(prefix.is_dir(), "the service created the prefix");
}

#[test]
fn a_failing_installer_ends_with_its_failure_text_and_a_cancelled_one_with_cancelled() {
    let fixture = fixture_app().expect("fixture app");
    let session = fixture_session(&fixture);
    let port = AppInstall::new(&session);
    let rt = runtime();
    let files = InstantFiles::named("Setup.exe", 2);
    let prefix = private_prefix(&fixture, "failing-game");
    let started = rt
        .block_on(port.start(form(&files, &prefix)))
        .expect("install starts");
    let mut feed = started.feed;
    let mut last = None;
    rt.block_on(async {
        while let Some(update) = feed.next().await {
            if matches!(update, InstallerUpdate::Finished { .. }) {
                last = Some(update);
            }
        }
    });
    let Some(InstallerUpdate::Finished {
        completion: Some(Err(error)),
        ..
    }) = last
    else {
        panic!("the failed run ends with its error: {last:?}");
    };
    assert_eq!(error.kind, ServiceErrorKind::Io);
    assert!(error.message.contains("status code 2"), "{}", error.message);

    // A blocked installer, cancelled by its owner: the run ends Cancelled.
    let files = InstantFiles::blocking("Setup.exe");
    let prefix = private_prefix(&fixture, "blocked-game");
    let started = rt
        .block_on(port.start(form(&files, &prefix)))
        .expect("install starts");
    let mut feed = started.feed;
    // The first event is the installer's first line; cancel once it runs.
    let first = rt.block_on(feed.next());
    assert!(
        matches!(first, Some(InstallerUpdate::Log { .. })),
        "{first:?}"
    );
    let _ = port_cancel(&port, &rt);
    let mut last = None;
    rt.block_on(async {
        while let Some(update) = feed.next().await {
            if matches!(update, InstallerUpdate::Finished { .. }) {
                last = Some(update);
            }
        }
    });
    let Some(InstallerUpdate::Finished {
        completion: Some(Err(error)),
        ..
    }) = last
    else {
        panic!("the cancelled run ends with its error: {last:?}");
    };
    assert_eq!(error.kind, ServiceErrorKind::Cancelled);
}

fn port_cancel(port: &AppInstall, rt: &tokio::runtime::Runtime) -> Result<(), ServiceErrorKind> {
    let cancel = port.cancel();
    rt.block_on(async {
        cancel.await;
    });
    Ok(())
}

#[test]
fn a_second_start_of_a_busy_owner_is_the_busy_slot() {
    let fixture = fixture_app().expect("fixture app");
    let session = fixture_session(&fixture);
    let port = AppInstall::new(&session);
    let rt = runtime();
    let files = InstantFiles::blocking("Setup.exe");
    let prefix = private_prefix(&fixture, "busy-game");
    let started = rt
        .block_on(port.start(form(&files, &prefix)))
        .expect("install starts");
    let mut feed = started.feed;
    assert!(matches!(
        rt.block_on(feed.next()),
        Some(InstallerUpdate::Log { .. })
    ));
    let second = rt.block_on(port.start(form(&files, &prefix)));
    assert!(
        matches!(second, Err(InstallStartError::Busy)),
        "the owner's second start is its busy slot: {:?}",
        second.as_ref().err()
    );
    let _ = port_cancel(&port, &rt);
    rt.block_on(async { while feed.next().await.is_some() {} });
}
