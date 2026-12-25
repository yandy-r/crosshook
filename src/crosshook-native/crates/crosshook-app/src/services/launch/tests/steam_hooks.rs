//! Post-exit hooks of a Steam game session (YAN-1489): they follow the game,
//! not the `steam-launch-helper.sh` child that exits while it still runs.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use crosshook_core::launch::{LaunchSessionRegistry, SessionKind, METHOD_STEAM_APPLAUNCH};
use crosshook_core::profile::{HookStage, LaunchHook};
use tokio::sync::oneshot;

use super::super::finalizer::SessionGuard;
use super::super::post_exit::PostExitHooks;
use super::super::steam_watch::{
    APPEAR_TIMEOUT, EXIT_MISS_THRESHOLD, POLL_INTERVAL, SIGNALLED_APPEAR_TIMEOUT,
};
use super::super::types::{EventPublisher, SessionContext};
use super::super::{LaunchEvents, LaunchService};
use super::cli::cli_service;
use super::helpers::{
    collect_until_exited, exit_code, session_context, with_game, Harness, LaunchCase, Metadata,
    Script, GUARD_PROFILE,
};

/// A post-exit hook that appends one line to a file each time it runs.
struct CountingHook {
    log: PathBuf,
    hook: LaunchHook,
}

impl CountingHook {
    fn new(harness: &Harness) -> Self {
        let log = harness.root.path().join("hook-runs");
        let script = harness.root.path().join("post-exit.sh");
        fs::write(
            &script,
            format!("#!/bin/sh\necho run >>'{}'\n", log.display()),
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        let hook = LaunchHook {
            id: "counting".into(),
            name: "counting".into(),
            path: script.to_string_lossy().into_owned(),
            stage: HookStage::PostExit,
            enabled: true,
            ..Default::default()
        };
        Self { log, hook }
    }

    fn runs(&self) -> usize {
        fs::read_to_string(&self.log).map_or(0, |log| log.lines().count())
    }
}

/// Stop at the helper's Exited event. The watch may still own the hooks.
async fn launch_until_helper_exit(
    harness: &Harness,
    service: &LaunchService,
    hook: &CountingHook,
    helper: &str,
) -> LaunchEvents {
    harness.spawner.push(Script::piped(helper));
    let mut request = harness.steam_request("steam-hooks");
    request.post_exit_hooks = vec![hook.hook.clone()];
    let mut session = service.start_game(request).await.expect("game starts");
    collect_until_exited(&mut session.events).await;
    session.events
}

/// Runs paused time for `limit`. Tokio does not advance it while a hook is
/// running on the blocking pool, so a hook due within `limit` has finished.
async fn run_for(limit: Duration) {
    tokio::time::pause();
    tokio::time::sleep(limit).await;
    tokio::time::resume();
}

/// Long enough for the watch to see that a visible game is gone.
const GAME_GONE: Duration = POLL_INTERVAL.saturating_mul(EXIT_MISS_THRESHOLD + 2);

#[tokio::test]
async fn hooks_run_once_when_the_game_exits_not_when_the_helper_does() {
    let harness = Harness::new(Metadata::Disabled);
    let hook = CountingHook::new(&harness);
    let (service, game) = with_game(&harness.service, true);

    launch_until_helper_exit(&harness, &service, &hook, "exit 0").await;
    run_for(Duration::from_secs(60 * 60)).await;
    assert_eq!(hook.runs(), 0, "the helper exited; the game still runs");
    assert_eq!(service.running_sessions_snapshot().sessions.len(), 1);

    game.store(false, Ordering::SeqCst);
    run_for(GAME_GONE).await;
    assert!(service.running_sessions_snapshot().sessions.is_empty());
    assert_eq!(hook.runs(), 1, "the game exited");

    run_for(APPEAR_TIMEOUT).await;
    assert_eq!(hook.runs(), 1, "hooks run once per session");
}

/// A launch Steam never turned into a game ends at the appear timeout, with
/// its hooks.
#[tokio::test]
async fn hooks_run_once_for_a_game_that_never_appears() {
    let harness = Harness::new(Metadata::Disabled);
    let hook = CountingHook::new(&harness);
    let (service, _game) = with_game(&harness.service, false);

    launch_until_helper_exit(&harness, &service, &hook, "exit 0").await;
    run_for(APPEAR_TIMEOUT / 2).await;
    assert_eq!(hook.runs(), 0, "Steam may still be starting the game");

    run_for(APPEAR_TIMEOUT).await;
    assert!(service.running_sessions_snapshot().sessions.is_empty());
    assert_eq!(hook.runs(), 1);
}

#[tokio::test]
async fn hooks_run_once_when_the_user_resets_the_session() {
    let harness = Harness::new(Metadata::Disabled);
    let hook = CountingHook::new(&harness);
    let (service, _game) = with_game(&harness.service, true);

    launch_until_helper_exit(&harness, &service, &hook, "exit 0").await;
    run_for(GAME_GONE).await;
    assert_eq!(hook.runs(), 0);

    assert_eq!(service.reset_sessions("steam-hooks"), 1);
    run_for(GAME_GONE).await;
    assert!(service.running_sessions_snapshot().sessions.is_empty());
    assert_eq!(hook.runs(), 1);
}

/// A failed helper never started the game: the session ends with it.
#[tokio::test]
async fn hooks_run_at_once_after_a_failed_helper() {
    let harness = Harness::new(Metadata::Disabled);
    let hook = CountingHook::new(&harness);
    let (service, _game) = with_game(&harness.service, false);

    let events = launch_until_helper_exit(&harness, &service, &hook, "exit 1").await;
    tokio::time::timeout(GAME_GONE, events.finished())
        .await
        .unwrap();
    assert!(service.running_sessions_snapshot().sessions.is_empty());
    assert_eq!(hook.runs(), 1);
}

#[tokio::test]
async fn cli_finishes_after_one_hook_when_no_game_appears_or_the_helper_fails() {
    for (helper, window) in [
        ("exit 0", APPEAR_TIMEOUT),
        ("kill -TERM $$", SIGNALLED_APPEAR_TIMEOUT),
        ("exit 3", Duration::ZERO),
    ] {
        let harness = Harness::new(Metadata::Disabled);
        let hook = CountingHook::new(&harness);
        let scripts = harness.root.path().join("helpers");
        let cli = cli_service(&harness, "steam-hooks", Some(scripts));
        let (service, _game) = with_game(&cli, false);
        let events = launch_until_helper_exit(&harness, &service, &hook, helper).await;

        tokio::time::pause();
        let start = tokio::time::Instant::now();
        tokio::time::timeout(window + GAME_GONE, events.finished())
            .await
            .expect("CLI finished within the expected window");
        assert!(start.elapsed() + POLL_INTERVAL >= window);
        assert_eq!(hook.runs(), 1);
        assert!(service.running_sessions_snapshot().sessions.is_empty());
        tokio::time::resume();
    }
}

/// A refused handoff (the watch is gone) leaves the hooks with the guard.
#[tokio::test]
async fn a_refused_handoff_still_runs_the_hooks() {
    let harness = Harness::new(Metadata::Disabled);
    let hook = CountingHook::new(&harness);
    let registry = Arc::new(LaunchSessionRegistry::new());
    let (id, _cancel) = registry.register(SessionKind::Game, GUARD_PROFILE);
    let (handoff, handoff_rx) = oneshot::channel();
    drop(handoff_rx);
    let case = LaunchCase::new(SessionKind::Game, METHOD_STEAM_APPLAUNCH, String::new());
    let ctx = SessionContext {
        operation_id: None,
        steam_handoff: Some(handoff),
        post_exit_hooks: Some(PostExitHooks {
            hooks: vec![hook.hook.clone()],
            ..Default::default()
        }),
        ..session_context(&harness, Arc::clone(&registry), id, &case)
    };
    let (publisher, _events) = EventPublisher::channel(id);

    SessionGuard::new(ctx, publisher)
        .finish(Some(exit_code(0)))
        .await;
    assert!(registry.snapshot().0.is_empty());
    assert_eq!(hook.runs(), 1);
}
