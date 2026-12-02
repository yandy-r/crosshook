//! Real `UpdateService` over the fake Proton: validation, an instant updater
//! (logs, then exit code 0), a failing one (exit code), and the profile list
//! (the fixture's two profiles are `proton_run`).

use crosshook_view_model::install::{
    UpdateGameForm, UpdateValidationError, UpdateValidationOutcome,
};

use super::InstantFiles;
use crate::bridge::call::EventSource as _;
use crate::bridge::{AppInstall, UpdatePort, UpdaterUpdate};
use crate::testing::{fixture_app, fixture_session};

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("test runtime")
}

fn form(files: &InstantFiles, prefix: &std::path::Path, profile: &str) -> UpdateGameForm {
    UpdateGameForm {
        profile_name: profile.to_owned(),
        updater_path: files.exe.display().to_string(),
        proton_path: files.proton.display().to_string(),
        prefix_path: prefix.display().to_string(),
        ..UpdateGameForm::default()
    }
}

#[test]
fn the_profile_list_keeps_proton_run_profiles_and_the_selected_one_loads() {
    let fixture = fixture_app().expect("fixture app");
    let session = fixture_session(&fixture);
    let port = AppInstall::new(&session);
    let rt = runtime();
    let list = rt.block_on(port.list_profiles()).expect("the list loads");
    assert_eq!(list.skipped, 0);
    assert!(
        list.proton_run_profiles
            .iter()
            .any(|name| name == "bench-game-0000"),
        "the fixture's proton_run profile is listed: {:?}",
        list.proton_run_profiles
    );
    // The selected profile loads with its runtime paths; an unknown name fails.
    let source = rt
        .block_on(port.load_profile("bench-game-0000".to_owned()))
        .expect("the profile loads");
    assert_eq!(
        source.steam_app_id, "9900000",
        "the fixture profile's Steam App ID"
    );
    assert!(rt
        .block_on(port.load_profile("missing".to_owned()))
        .is_err());
}

#[test]
fn an_instant_updater_streams_its_output_then_its_exit_code() {
    let fixture = fixture_app().expect("fixture app");
    let session = fixture_session(&fixture);
    let port = AppInstall::new(&session);
    let files = InstantFiles::named("Update.exe", 0);
    let rt = runtime();
    let prefix = files._root.path().join("prefix");
    std::fs::create_dir_all(&prefix).expect("the update prefix exists");
    let mut request = form(&files, &prefix, "bench-game-0000");
    request.updater_path = files
        .exe
        .with_file_name("Missing.exe")
        .display()
        .to_string();
    assert_eq!(
        rt.block_on(port.validate(request)),
        UpdateValidationOutcome::Invalid(UpdateValidationError::UpdaterPathMissing)
    );
    let request = form(&files, &prefix, "bench-game-0000");
    assert_eq!(
        rt.block_on(port.validate(request.clone())),
        UpdateValidationOutcome::Passed
    );
    let started = rt
        .block_on(port.start(request))
        .unwrap_or_else(|error| panic!("update starts: {error:?}"));
    let started_run_id = started.result.run_id.clone();
    assert!(started.result.succeeded);
    assert!(!started.result.helper_log_path.is_empty());
    let mut feed = started.feed;
    let mut updates = Vec::new();
    rt.block_on(async {
        while let Some(update) = feed.next().await {
            updates.push(update);
        }
    });
    assert!(updates.iter().all(|update| match update {
        UpdaterUpdate::Log { run_id, .. } | UpdaterUpdate::Finished { run_id, .. } => {
            *run_id == started_run_id
        }
    }));
    let finished = updates
        .iter()
        .position(|update| matches!(update, UpdaterUpdate::Finished { .. }))
        .expect("Finished position");
    assert!(
        updates[..finished]
            .iter()
            .all(|update| matches!(update, UpdaterUpdate::Log { .. })),
        "every log precedes Finished"
    );
    assert!(matches!(
        updates.last(),
        Some(UpdaterUpdate::Finished {
            completion: Some(done),
            ..
        }) if done.code == Some(0) && done.signal.is_none()
    ));
    assert!(updates.iter().any(|update| matches!(
        update,
        UpdaterUpdate::Log {
            update: crate::bridge::LogUpdate::Lines(lines),
            ..
        } if lines.iter().any(|line| line == "before-exit")
    )));

    // A failing updater reports its exit code.
    let files = InstantFiles::named("Update.exe", 4);
    let started = rt
        .block_on(port.start(form(&files, &prefix, "bench-game-0000")))
        .expect("update starts");
    let mut feed = started.feed;
    let mut last = None;
    rt.block_on(async {
        while let Some(update) = feed.next().await {
            if matches!(update, UpdaterUpdate::Finished { .. }) {
                last = Some(update);
            }
        }
    });
    assert!(matches!(
        last,
        Some(UpdaterUpdate::Finished {
            completion: Some(done),
            ..
        }) if done.code == Some(4)
    ));
}
