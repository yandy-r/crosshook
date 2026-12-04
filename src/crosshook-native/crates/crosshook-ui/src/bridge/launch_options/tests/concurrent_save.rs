use crosshook_app::WriteOrigin;

use super::super::super::profile_write::{save_checked, WriteRefusal};
use super::*;

#[test]
#[allow(clippy::disallowed_methods)] // This fixture uses one Tokio worker and has no UI thread.
fn concurrent_section_save_survives_an_environment_autosave() {
    let fixture = fixture_app().expect("fixture app");
    let port = AppLaunchOptions::for_fixture(&fixture);
    let loaded = wait(port.load_environment(GAME.to_owned())).expect("load environment");
    let app = fixture.app().clone();

    let outcome = run_on_app(&fixture, async move {
        let (build_started, start_section) = tokio::sync::oneshot::channel();
        let (section_saved, section_finished) = std::sync::mpsc::channel();
        let writer = app.services().profiles.clone();
        let section = app.spawn(async move {
            start_section.await.expect("autosave started building");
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

        let outcome = save_checked(
            &app,
            GAME.to_owned(),
            WriteOrigin::new(1, 1),
            Some(&loaded.revision),
            false,
            move |disk| {
                let mut profile = disk.expect("existing profile").clone();
                build_started.send(()).expect("start concurrent save");
                // When the check and save share the lock, the section writer
                // can only finish once this builder returns.
                let _ = tokio::task::block_in_place(|| {
                    section_finished.recv_timeout(Duration::from_secs(2))
                });
                profile
                    .launch
                    .custom_env_vars
                    .insert("EXAMPLE".to_owned(), "1".to_owned());
                profile
            },
        )
        .await;
        section.await.expect("section task finished");
        outcome
    });

    let stored = on_disk(&fixture, GAME);
    assert_eq!(
        stored.launch.command_arguments.custom_args,
        ["--concurrent"]
    );
    match outcome {
        Ok(_) => assert_eq!(stored.launch.custom_env_vars.get("EXAMPLE").unwrap(), "1"),
        Err(WriteRefusal::ChangedOnDisk { .. }) => {}
        Err(error) => panic!("unexpected autosave failure: {error:?}"),
    }
}
