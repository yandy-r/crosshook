//! YAN-2842: on a native build a `steam_applaunch` trainer's session lasts as
//! long as the trainer itself and ends through the game's linked cascade.
//!
//! The old host helper detached the trainer (`setsid … &`) and exited 0, so
//! the session ended at once and nothing tracked or tore down the trainer.

use std::fs;
use std::path::Path;
use std::time::Duration;

use crosshook_core::launch::{
    session_profile_key_for_name, SessionKind, TeardownReason, METHOD_STEAM_APPLAUNCH,
};

use super::super::{InjectionLevel, InjectionSource, LaunchEnv, LaunchEvent};
use super::helpers::{Harness, Metadata, Script};

const NATIVE: LaunchEnv = LaunchEnv {
    is_flatpak: false,
    inside_gamescope_session: false,
};
const TEARDOWN_MESSAGE: &str = "Trainer session teardown was recorded.";

fn exited(events: &[LaunchEvent]) -> usize {
    events
        .iter()
        .filter(|event| matches!(event, LaunchEvent::Exited { .. }))
        .count()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_steam_trainer_session_lives_until_the_trainer_and_records_the_game_exit() {
    let harness = Harness::new(Metadata::Disabled);
    let service = harness.service.clone().with_env(NATIVE);
    let profile = "steam-trainer-lifetime";
    let key = session_profile_key_for_name(Some(profile));
    let registry = service.registry();
    // A running Steam game of the same profile (after the helper handoff, the
    // Steam watch owns its session); the trainer links to it at start.
    let (game_id, _game_rx) = registry.register(SessionKind::Game, key.clone());

    let release = harness.root.path().join("release-trainer");
    harness.spawner.push(Script::piped(format!(
        "while [ ! -f '{}' ]; do sleep 0.02; done; echo trainer-done",
        release.display()
    )));
    let mut request = harness.steam_request(profile);
    assert_eq!(request.method, METHOD_STEAM_APPLAUNCH);
    request.profile_name = Some(profile.to_string());
    let proton = request.steam.proton_path.clone();
    let trainer = request.trainer_host_path.clone();
    let mut session = service
        .start_trainer(request)
        .await
        .expect("trainer starts");
    assert_eq!(session.kind, SessionKind::Trainer);

    // The session's child is the trainer's own `proton run` (no gamescope
    // here, umu off for Steam trainers), never the detaching helper.
    let command = harness.spawner.captured().remove(0);
    assert_eq!(
        command.program,
        std::ffi::OsString::from(&proton),
        "{command:?}"
    );
    assert_eq!(
        command.args,
        vec![
            std::ffi::OsString::from("run"),
            std::ffi::OsString::from(&trainer)
        ],
        "{command:?}"
    );

    // The old helper's session ended as soon as the helper exited; this one
    // stays until the trainer's own process does.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(
        registry
            .sessions_for_profile(&key, Some(SessionKind::Trainer))
            .contains(&session.id),
        "the trainer session is still registered while the trainer runs"
    );
    let queued = session.events.drain_ready();
    assert_eq!(
        exited(&queued),
        0,
        "no Exited while the trainer runs: {queued:?}"
    );

    // The game ends: its cascade reaches the trainer session. Without trainer
    // gamescope it only records the reason (LaunchService has no kill path);
    // with gamescope, the session's own watchdog tears the compositor down.
    assert_eq!(
        registry.cancel_linked_children(game_id, TeardownReason::LinkedSessionExit),
        1,
        "the trainer is linked to the game"
    );
    registry.deregister(game_id);
    for _ in 0..50 {
        tokio::task::yield_now().await;
    }
    let log_path = session.log_path.clone();
    fs::write(&release, b"go").unwrap();
    let mut events = queued;
    events.extend(Harness::collect(session).await);

    assert_eq!(exited(&events), 1, "exactly one Exited: {events:?}");
    assert!(matches!(events.last(), Some(LaunchEvent::Exited { .. })));
    assert!(
        events.iter().any(|event| matches!(
            event,
            LaunchEvent::Injection { event, .. }
                if event.level == InjectionLevel::Warning
                    && event.source == InjectionSource::Runtime
                    && event.message == TEARDOWN_MESSAGE
        )),
        "the trainer recorded the game's LinkedSessionExit: {events:?}"
    );
    let _ = fs::remove_file(Path::new(&log_path));
}
