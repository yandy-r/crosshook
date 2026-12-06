//! A section write that lands while an editor autosave is in progress
//! survives it: the editor's revision check, build and write run under the
//! `ProfileWriter` lock (YAN-3110).
#![allow(clippy::disallowed_methods)] // One Tokio worker, no UI thread.

use std::time::Duration;

use crosshook_app::services::profiles::CommandArgumentsPayload;
use crosshook_app::WriteOrigin;

use super::super::super::fixture::{fixture_app, FixtureApp};
use super::super::super::profile_editor::load_for_edit;
use super::*;

const GAME: &str = "bench-game-0000";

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

#[test]
fn concurrent_section_save_survives_an_editor_autosave() {
    let fixture = fixture_app().expect("fixture app");
    let app = fixture.app().clone();

    let outcome = run_on_app(&fixture, async move {
        let disk = load_for_edit(&app, GAME.to_owned()).await.expect("load");
        let base = ProfileBase(disk);
        let mut draft = ProfileDraft::from_profile(&base.0, GAME);
        draft.identity.game_name = "Edited by the editor".to_owned();
        let job = SaveJob {
            origin: WriteOrigin::new(1, 1),
            name: GAME.to_owned(),
            expected: Some(loaded_revision(&base)),
            base,
            draft,
            keep_mine: false,
        };

        let (build_started, start_section) = tokio::sync::oneshot::channel();
        let (section_saved, section_finished) = std::sync::mpsc::channel();
        let writer = app.services().profiles.clone();
        let section = app.spawn(async move {
            start_section.await.expect("autosave reached its write");
            writer
                .save_command_arguments(
                    GAME.to_owned(),
                    CommandArgumentsPayload {
                        enabled_argument_ids: Vec::new(),
                        custom_args: vec!["--concurrent".to_owned()],
                    },
                    None,
                )
                .await
                .expect("save command arguments");
            let _ = section_saved.send(());
        });

        let outcome = write_with(app.clone(), job, move || {
            build_started.send(()).expect("start the section save");
            // With the check and write under the writer lock, the section
            // save can only finish once the editor's write is done.
            let _ = tokio::task::block_in_place(|| {
                section_finished.recv_timeout(Duration::from_secs(2))
            });
        })
        .await;
        section.await.expect("section task finished");
        outcome
    });

    let stored = fixture
        .app()
        .stores()
        .profiles
        .load(GAME)
        .expect("profile on disk");
    assert_eq!(
        stored.launch.command_arguments.custom_args,
        ["--concurrent"],
        "the editor's older snapshot replaced a concurrent section write"
    );
    match outcome {
        SaveOutcome::Committed { .. } => assert_eq!(stored.game.name, "Edited by the editor"),
        SaveOutcome::ChangedOnDisk { .. } => {}
        SaveOutcome::Failed(error) => panic!("unexpected autosave failure: {error:?}"),
    }
}
