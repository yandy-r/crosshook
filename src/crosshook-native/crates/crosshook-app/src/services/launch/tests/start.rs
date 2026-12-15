//! Start-path contracts exercised through the public entry points.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crosshook_core::launch::{LaunchSessionRegistry, SessionId, SessionKind};
use crosshook_core::profile::{HookStage, LaunchHook};
use tokio::process::{Child, Command};

use super::super::{InjectionLevel, LaunchEvent, ProcessSpawner};
use super::helpers::{FakeSpawner, Harness, Metadata, Script};
use crate::log_tail::LogBatch;

fn logs_for_slug_in(dir: &Path, slug: &str) -> Vec<PathBuf> {
    let prefixes = [format!("game-{slug}-"), format!("trainer-{slug}-")];
    match fs::read_dir(dir) {
        Ok(entries) => entries
            .map(|entry| entry.expect("log directory entry").path())
            .filter(|path| {
                path.file_name().is_some_and(|name| {
                    prefixes
                        .iter()
                        .any(|prefix| name.to_string_lossy().starts_with(prefix))
                })
            })
            .collect(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(error) => panic!("read log directory: {error}"),
    }
}

#[tokio::test]
async fn an_unusable_log_directory_fails_the_start_before_any_spawn() {
    let harness = Harness::with_unusable_log_dir(Metadata::Enabled);
    for trainer in [false, true] {
        let request = harness.proton_request("no-log-dir");
        let error = if trainer {
            harness.service.start_trainer(request).await
        } else {
            harness.service.start_game(request).await
        }
        .expect_err("start fails without a log directory");

        assert!(
            error
                .error
                .to_string()
                .contains("no private log directory available"),
            "{}",
            error.error
        );
        assert!(harness.spawner.captured().is_empty());
        assert!(harness
            .service
            .running_sessions_snapshot()
            .sessions
            .is_empty());
    }
}

#[tokio::test]
async fn invalid_requests_fail_before_any_side_effect() {
    let harness = Harness::new(Metadata::Enabled);
    for trainer in [false, true] {
        let mut request = harness.proton_request("invalid");
        // A unique basename keeps each loop iteration's slug distinct.
        let unique_name = harness.root.path().file_name().unwrap().to_string_lossy();
        request.game_path = harness
            .root
            .path()
            .join(format!("invalid-{unique_name}.exe"))
            .to_string_lossy()
            .into_owned();
        request.method = "unsupported-method".to_string();
        let slug = request.log_target_slug();
        assert!(logs_for_slug_in(&harness.log_dir, &slug).is_empty());

        let error = if trainer {
            harness.service.start_trainer(request).await
        } else {
            harness.service.start_game(request).await
        }
        .expect_err("invalid request rejected");

        assert!(error.events.is_empty());
        assert!(harness
            .service
            .running_sessions_snapshot()
            .sessions
            .is_empty());
        assert!(harness.spawner.captured().is_empty());
        assert!(harness
            .service
            .launch_history("invalid".into(), None)
            .await
            .unwrap()
            .is_empty());
        assert!(
            logs_for_slug_in(&harness.log_dir, &slug).is_empty(),
            "validation must precede log creation"
        );
    }
}

#[tokio::test]
async fn spawn_failures_deregister_without_history_and_replay_trainer_injections() {
    let harness = Harness::new(Metadata::Enabled);
    for trainer in [false, true] {
        let request = harness.proton_request("spawn-failure");
        harness
            .spawner
            .fail_next(io::Error::other("scripted spawn failure"));
        let error = if trainer {
            harness.service.start_trainer(request).await
        } else {
            harness.service.start_game(request).await
        }
        .expect_err("spawn fails");

        assert!(harness
            .service
            .running_sessions_snapshot()
            .sessions
            .is_empty());
        assert!(harness
            .service
            .launch_history("spawn-failure".into(), None)
            .await
            .unwrap()
            .is_empty());
        if trainer {
            assert_eq!(
                error.to_string(),
                "failed to launch trainer (method=proton_run): scripted spawn failure"
            );
            assert_eq!(error.events.len(), 2);
            let id = error.events[0].session_id();
            for (event, message, level) in [
                (
                    &error.events[0],
                    "Trainer launch requested.",
                    InjectionLevel::Info,
                ),
                (
                    &error.events[1],
                    "Trainer launch failed before the trainer process started.",
                    InjectionLevel::Error,
                ),
            ] {
                assert_eq!(event.session_id(), id);
                let LaunchEvent::Injection { event, .. } = event else {
                    panic!("spawn failure replays injection events only");
                };
                assert_eq!(event.message, message);
                assert_eq!(event.level, level);
                assert_eq!(event.session_kind, SessionKind::Trainer);
            }
        } else {
            assert_eq!(
                error.to_string(),
                "failed to launch helper: scripted spawn failure"
            );
            assert!(error.events.is_empty());
        }
        let captured = harness.spawner.captured();
        assert_eq!(captured.len(), usize::from(trainer) + 1);
    }
}

fn lines(events: &[LaunchEvent]) -> Vec<&str> {
    events
        .iter()
        .flat_map(|event| match event {
            LaunchEvent::Log {
                batch: LogBatch::Lines(lines),
                ..
            } => lines.iter().map(String::as_str).collect::<Vec<_>>(),
            _ => Vec::new(),
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_event_has_its_own_session_id_and_receivers_never_mix_lines() {
    let harness = Harness::new(Metadata::Enabled);
    harness.spawner.push(Script::piped(
        "printf 'game-only-line\\n'; printf 'game-error-line\\n' >&2; exit 7",
    ));
    harness.spawner.push(Script::piped(
        "printf 'trainer-only-line\\n'; printf 'trainer-error-line\\n' >&2; exit 8",
    ));
    let game = harness
        .service
        .start_game(harness.proton_request("game-events"))
        .await
        .unwrap();
    let trainer = harness
        .service
        .start_trainer(harness.proton_request("trainer-events"))
        .await
        .unwrap();
    let game_id = game.id;
    let trainer_id = trainer.id;
    assert_ne!(game_id, trainer_id);
    let (game_events, trainer_events) =
        tokio::join!(Harness::collect(game), Harness::collect(trainer));

    for (events, id) in [(&game_events, game_id), (&trainer_events, trainer_id)] {
        assert!(events.iter().all(|event| event.session_id() == id));
        assert!(matches!(events.last(), Some(LaunchEvent::Exited { .. })));
        assert_eq!(
            events
                .iter()
                .filter(|event| matches!(event, LaunchEvent::Exited { .. }))
                .count(),
            1
        );
        assert!(
            events
                .iter()
                .any(|event| matches!(event, LaunchEvent::Diagnostic { .. })),
            "nonzero exit surfaces a diagnostic"
        );
    }
    assert!(trainer_events
        .iter()
        .any(|event| matches!(event, LaunchEvent::Injection { .. })));
    assert!(!game_events
        .iter()
        .any(|event| matches!(event, LaunchEvent::Injection { .. })));
    let game_lines = lines(&game_events);
    let trainer_lines = lines(&trainer_events);
    assert!(game_lines.contains(&"game-only-line"));
    assert!(game_lines.contains(&"game-error-line"));
    assert!(trainer_lines.contains(&"trainer-only-line"));
    assert!(trainer_lines.contains(&"trainer-error-line"));
    assert!(game_lines.iter().all(|line| !line.contains("trainer-")));
    assert!(trainer_lines.iter().all(|line| !line.contains("game-")));
}

#[tokio::test]
async fn disabled_metadata_still_delivers_exactly_one_terminal_event_last() {
    let harness = Harness::new(Metadata::Disabled);
    for trainer in [false, true] {
        harness.spawner.push(Script::piped("printf 'last-line\\n'"));
        let request = harness.proton_request("disabled");
        let mut session = if trainer {
            harness.service.start_trainer(request).await
        } else {
            harness.service.start_game(request).await
        }
        .unwrap();
        let id = session.id;
        let events = tokio::time::timeout(Duration::from_secs(10), async {
            let mut events = Vec::new();
            while let Some(event) = session.events.recv().await {
                events.push(event);
            }
            events
        })
        .await
        .expect("stream closes after Exited");
        assert!(events.iter().all(|event| event.session_id() == id));
        assert_eq!(
            events
                .iter()
                .filter(|event| matches!(event, LaunchEvent::Exited { .. }))
                .count(),
            1
        );
        assert!(matches!(
            events.last(),
            Some(LaunchEvent::Exited {
                code: Some(0),
                signal: None,
                ..
            })
        ));
    }
}

#[tokio::test]
async fn session_returns_created_log_path_and_appended_pre_hook_warning() {
    let harness = Harness::new(Metadata::Disabled);
    for trainer in [false, true] {
        let mut request = harness.proton_request("hook-warning");
        request.pre_launch_hooks.push(LaunchHook {
            id: "missing-hook".into(),
            name: "Missing hook".into(),
            enabled: true,
            stage: HookStage::PreLaunch,
            ..Default::default()
        });
        let session = if trainer {
            harness.service.start_trainer(request).await
        } else {
            harness.service.start_game(request).await
        }
        .unwrap();
        let log_path = session.log_path.clone();
        assert!(log_path.is_file());
        assert_eq!(log_path.parent(), Some(harness.log_dir.as_path()));
        let prefix = if trainer { "trainer-" } else { "game-" };
        assert!(log_path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with(prefix));
        assert_eq!(
            session.warnings.last().unwrap().code.as_deref(),
            Some("launch_hook_missing")
        );
        Harness::collect(session).await;
    }
}

/// MEDIUM regression: the harness log dir is private to this test run, so
/// sessions log only into the injected directory and nowhere else.
#[tokio::test]
async fn sessions_log_into_the_injected_private_dir_only() {
    let harness = Harness::new(Metadata::Disabled);
    harness.spawner.push(Script::piped("printf 'iso-game\\n'"));
    harness
        .spawner
        .push(Script::piped("printf 'iso-trainer\\n'"));
    let game = harness
        .service
        .start_game(harness.proton_request("isolation"))
        .await
        .unwrap();
    let trainer = harness
        .service
        .start_trainer(harness.proton_request("isolation"))
        .await
        .unwrap();
    let game_log = game.log_path.clone();
    let trainer_log = trainer.log_path.clone();

    assert_eq!(game_log.parent(), Some(harness.log_dir.as_path()));
    assert_eq!(trainer_log.parent(), Some(harness.log_dir.as_path()));
    assert_ne!(game_log, trainer_log, "each session gets its own file");
    // Both logs live under the injected tempdir's private log directory, and
    // that directory holds exactly the two session logs (nothing else is
    // written beside them).
    assert!(game_log.starts_with(harness.root.path()));
    assert!(trainer_log.starts_with(harness.root.path()));
    let slug = harness.proton_request("isolation").log_target_slug();
    let mut created = logs_for_slug_in(&harness.log_dir, &slug);
    created.sort();
    let mut expected = vec![game_log.clone(), trainer_log.clone()];
    expected.sort();
    assert_eq!(
        created, expected,
        "the injected log dir holds exactly this run's session logs"
    );

    let (game_events, trainer_events) =
        tokio::join!(Harness::collect(game), Harness::collect(trainer));
    assert!(lines(&game_events).contains(&"iso-game"));
    assert!(lines(&trainer_events).contains(&"iso-trainer"));
}

/// MEDIUM regression: two same-millisecond sessions with one slug must get
/// distinct, non-truncated log files.
#[tokio::test]
async fn same_slug_sessions_in_one_dir_never_share_or_truncate_a_log() {
    let harness = Harness::new(Metadata::Disabled);
    for round in 0..8 {
        harness.spawner.push(Script::piped("printf 'shared-a\\n'"));
        harness.spawner.push(Script::piped("printf 'shared-b\\n'"));
        let first = harness
            .service
            .start_game(harness.proton_request("shared-slug"))
            .await
            .unwrap();
        let second = harness
            .service
            .start_game(harness.proton_request("shared-slug"))
            .await
            .unwrap();
        let (first_log, second_log) = (first.log_path.clone(), second.log_path.clone());

        assert_eq!(first_log.parent(), Some(harness.log_dir.as_path()));
        assert_ne!(
            first_log, second_log,
            "round {round}: same-millisecond sessions never share one log file"
        );

        let (first_events, second_events) =
            tokio::join!(Harness::collect(first), Harness::collect(second));
        assert!(lines(&first_events).contains(&"shared-a"));
        assert!(lines(&second_events).contains(&"shared-b"));
        // Each file holds exactly its own session's line: no truncation and
        // no cross-writes when both sessions append concurrently.
        assert_eq!(
            fs::read_to_string(&first_log).unwrap().trim(),
            "shared-a",
            "round {round}: the first session's log keeps its own bytes"
        );
        assert_eq!(
            fs::read_to_string(&second_log).unwrap().trim(),
            "shared-b",
            "round {round}: the second session's log keeps its own bytes"
        );
    }
}

struct LinkedAtSpawn {
    registry: Arc<LaunchSessionRegistry>,
    parent: SessionId,
    inner: Arc<FakeSpawner>,
}

impl ProcessSpawner for LinkedAtSpawn {
    fn spawn(&self, command: &mut Command) -> io::Result<Child> {
        let (sessions, _) = self.registry.snapshot();
        let trainers: Vec<_> = sessions
            .iter()
            .filter(|info| {
                info.profile_key == "linked-at-spawn" && info.kind == SessionKind::Trainer
            })
            .collect();
        assert_eq!(trainers.len(), 1, "trainer registered before spawning");
        assert_eq!(
            trainers[0].parent,
            Some(self.parent),
            "parent link already installed before spawning"
        );
        self.inner.spawn(command)
    }
}

#[tokio::test]
async fn trainer_is_registered_and_linked_to_its_game_before_spawn() {
    let harness = Harness::new(Metadata::Disabled);
    let (parent, _cancel_rx) = harness
        .service
        .registry
        .register(SessionKind::Game, "linked-at-spawn");
    let service = harness
        .service
        .clone()
        .with_spawner(Arc::new(LinkedAtSpawn {
            registry: harness.service.registry.clone(),
            parent,
            inner: harness.spawner.clone(),
        }));
    let session = service
        .start_trainer(harness.proton_request("linked-at-spawn"))
        .await
        .unwrap();
    Harness::collect(session).await;
    harness.service.registry.deregister(parent);
}

/// YAN-2822: a profile that still holds a runtime-reserved env key launches
/// without it, and the session carries one warning per dropped key.
#[tokio::test]
async fn reserved_custom_env_keys_are_dropped_with_a_warning_not_refused() {
    let harness = Harness::new(Metadata::Disabled);
    let mut request = harness.proton_request("reserved-env");
    request.custom_env_vars = [
        ("LD_PRELOAD", "/tmp/dropped-preload.so"),
        ("path", "/tmp/dropped-path"),
        ("DXVK_HUD", "fps"),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_string(), value.to_string()))
    .collect();

    let session = harness.service.start_game(request).await.unwrap();

    let reserved: Vec<_> = session
        .warnings
        .iter()
        .filter(|issue| issue.code.as_deref() == Some("custom_env_var_reserved_key"))
        .collect();
    assert_eq!(reserved.len(), 2);
    assert!(reserved
        .iter()
        .all(|issue| issue.severity == crosshook_core::launch::ValidationSeverity::Warning));
    let captured = harness.spawner.captured();
    assert_eq!(captured.len(), 1);
    let values: Vec<_> = captured[0].envs.values().flatten().collect();
    assert!(values
        .iter()
        .all(|value| !value.to_string_lossy().starts_with("/tmp/dropped")));
    assert!(values.iter().any(|value| value.to_str() == Some("fps")));
    Harness::collect(session).await;
}
