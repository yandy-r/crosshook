//! `proton_run` game exit watch (YAN-3096): a game session ends when the
//! game executable is gone, even while Proton's `steam.exe` wrapper (the
//! session's child) lingers because a trainer still runs in the prefix.

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use crosshook_core::launch::{
    LaunchRequest, LaunchSessionRegistry, SessionId, SessionKind, TeardownReason,
};
use tokio::sync::{broadcast, oneshot};
use tokio::task::JoinHandle;

use super::super::finalizer::CascadeOnce;
use super::super::gamescope::CancelConsumer;
use super::super::proton_watch::{proton_game_exe, watch_proton_game, ProtonWatch};
use super::super::steam_watch::{APPEAR_TIMEOUT, EXIT_MISS_THRESHOLD, POLL_INTERVAL};
use super::super::LaunchEvent;
use super::helpers::{Harness, Metadata, Script};
use super::steam_watch::{advance, settle, ScriptedProbe};
use crate::events::{AppEvent, EventReceiver};

const PROFILE: &str = "proton-watch";

/// Script of a child that writes its pid, then blocks until `release`
/// exists: a Proton wrapper kept alive by another process in the prefix.
fn lingering_wrapper(release: &Path, pid_file: &Path) -> Script {
    Script::piped(format!(
        "echo $$ > '{}'; while [ ! -f '{}' ]; do sleep 0.02; done",
        pid_file.display(),
        release.display(),
    ))
}

async fn wait_for_pid(pid_file: &Path) -> u32 {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(text) = fs::read_to_string(pid_file) {
                if let Ok(pid) = text.trim().parse::<u32>() {
                    return pid;
                }
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the wrapper writes its pid file")
}

fn process_alive(pid: u32) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

/// The next bus `SessionExited` of a game session, as `(code, signal)`.
async fn game_exit_within(rx: &mut EventReceiver, limit: Duration) -> (Option<i32>, Option<i32>) {
    tokio::time::timeout(limit, async {
        loop {
            if let Some(AppEvent::SessionExited {
                kind: SessionKind::Game,
                code,
                signal,
                ..
            }) = rx.recv().await
            {
                return (code, signal);
            }
        }
    })
    .await
    .expect("the game session ends within the limit")
}

/// The regression: the game is seen, then gone for
/// [`EXIT_MISS_THRESHOLD`] probes while the wrapper child stays alive. The
/// game session must end and send `LinkedSessionExit` to its trainer exactly
/// once, without touching the wrapper; the wrapper's later exit still ends
/// the event stream with one `Exited`.
#[tokio::test]
async fn a_game_that_exits_ends_its_session_while_the_wrapper_lingers() {
    let mut harness = Harness::new(Metadata::Enabled);
    let probe = ScriptedProbe::new(&[true, false]);
    let scripted = probe.probe();
    harness.service = harness
        .service
        .clone()
        .with_probe(Arc::new(move |_exe: String| {
            scripted("Game.exe".to_string())
        }));
    let release = harness.root.path().join("release");
    let pid_file = harness.root.path().join("pid");
    harness.spawner.push(lingering_wrapper(&release, &pid_file));
    let mut rx = harness.events.subscribe();

    let mut request = harness.proton_request(PROFILE);
    request.profile_name = Some(PROFILE.to_string());
    let session = harness
        .service
        .start_game(request)
        .await
        .expect("proton_run game starts");
    let wrapper_pid = wait_for_pid(&pid_file).await;
    let (_trainer, mut trainer_rx, parent) = harness
        .service
        .registry()
        .register_and_link_to_parent_of_kind(SessionKind::Trainer, PROFILE, SessionKind::Game);
    assert_eq!(parent, Some(session.id), "the trainer links to the game");

    // Only the watch's poll timers drive progress; paused time runs them.
    tokio::time::pause();
    let limit = POLL_INTERVAL * (EXIT_MISS_THRESHOLD + 3);
    assert_eq!(
        game_exit_within(&mut rx, limit).await,
        (None, None),
        "the watch ends the game session with no exit status"
    );
    assert_eq!(
        trainer_rx.try_recv(),
        Ok(TeardownReason::LinkedSessionExit),
        "the game's exit cascades to its trainer"
    );
    assert!(
        process_alive(wrapper_pid),
        "the watch never signals the wrapper"
    );
    let games = harness
        .service
        .running_sessions_snapshot()
        .sessions
        .into_iter()
        .filter(|running| running.kind == SessionKind::Game)
        .count();
    assert_eq!(games, 0, "no game session is left registered");

    // The wrapper exits later (the trainer quit): the stream still ends with
    // exactly one `Exited`, and the trainer is not cascaded to again.
    tokio::time::resume();
    fs::write(&release, b"go").unwrap();
    let events = Harness::collect(session).await;
    assert_eq!(
        events
            .iter()
            .filter(|event| matches!(event, LaunchEvent::Exited { .. }))
            .count(),
        1,
        "exactly one Exited: {events:?}"
    );
    assert!(matches!(events.last(), Some(LaunchEvent::Exited { .. })));
    assert_eq!(
        trainer_rx.try_recv(),
        Err(broadcast::error::TryRecvError::Empty),
        "the cascade is sent once"
    );
}

/// One watch on a fresh registry, with a linked trainer.
struct Watched {
    registry: Arc<LaunchSessionRegistry>,
    id: SessionId,
    trainer_rx: broadcast::Receiver<TeardownReason>,
    cascade: CascadeOnce,
    stop: Option<oneshot::Sender<()>>,
    task: JoinHandle<()>,
}

impl Watched {
    fn registered(&self) -> bool {
        self.registry
            .snapshot()
            .0
            .iter()
            .any(|info| info.session_id == self.id)
    }
}

/// Started and parked on its first poll timer.
async fn start_watch(probe: &ScriptedProbe) -> Watched {
    let registry = Arc::new(LaunchSessionRegistry::new());
    let (id, _cancel_rx) = registry.register(SessionKind::Game, PROFILE);
    let (_trainer, trainer_rx, parent) = registry.register_and_link_to_parent_of_kind(
        SessionKind::Trainer,
        PROFILE,
        SessionKind::Game,
    );
    assert_eq!(parent, Some(id));
    let cascade = CascadeOnce::default();
    let (stop, stop_rx) = oneshot::channel();
    let watch = ProtonWatch {
        session_id: id,
        exe_name: "Game.exe".to_string(),
        registry: Arc::clone(&registry),
        probe: probe.probe(),
        cascade: cascade.clone(),
    };
    let task = tokio::spawn(watch_proton_game(watch, stop_rx));
    settle().await;
    Watched {
        registry,
        id,
        trainer_rx,
        cascade,
        stop: Some(stop),
        task,
    }
}

#[test]
fn only_proton_run_game_launches_get_the_watch() {
    let harness = Harness::new(Metadata::Disabled);
    let proton = harness.proton_request("watch-choice");
    let exe = proton.game_executable_name();
    assert_eq!(exe, "watch-choice.exe");
    assert_eq!(
        proton_game_exe(
            &proton,
            SessionKind::Game,
            "proton_run",
            &CancelConsumer::Drain
        ),
        Some(exe)
    );
    assert_eq!(
        proton_game_exe(
            &proton,
            SessionKind::Trainer,
            "proton_run",
            &CancelConsumer::Drain
        ),
        None
    );
    assert_eq!(
        proton_game_exe(
            &proton,
            SessionKind::Game,
            "steam_applaunch",
            &CancelConsumer::Drain
        ),
        None,
        "Steam games keep the Steam watch only"
    );
    assert_eq!(
        proton_game_exe(&proton, SessionKind::Game, "native", &CancelConsumer::Drain),
        None
    );
    let watchdog = CancelConsumer::Watchdog {
        pid: 42,
        exe_name: "watch-choice.exe".to_string(),
        capture: None,
    };
    assert_eq!(
        proton_game_exe(&proton, SessionKind::Game, "proton_run", &watchdog),
        None,
        "a gamescope game session is ended by its watchdog"
    );
    let trainer_only = LaunchRequest {
        launch_trainer_only: true,
        ..proton.clone()
    };
    assert_eq!(
        proton_game_exe(
            &trainer_only,
            SessionKind::Game,
            "proton_run",
            &CancelConsumer::Drain
        ),
        None
    );
}

/// A game never seen (unknown probes included) leaves the session to its
/// child: the watch stops at the appear window and touches nothing.
#[tokio::test(start_paused = true)]
async fn a_game_never_seen_leaves_the_session_to_its_child() {
    let probe = ScriptedProbe::with_unknowns(&[None, Some(false)]);
    let mut watched = start_watch(&probe).await;
    for _ in 0..=APPEAR_TIMEOUT.as_secs() / POLL_INTERVAL.as_secs() {
        advance(POLL_INTERVAL).await;
    }
    assert!(watched.task.is_finished(), "the watch gave up");
    assert!(watched.registered(), "the session is still the child's");
    assert_eq!(
        watched.trainer_rx.try_recv(),
        Err(broadcast::error::TryRecvError::Empty)
    );
    let calls = probe.calls();
    advance(POLL_INTERVAL * 5).await;
    assert_eq!(probe.calls(), calls, "no probing after the watch gave up");
}

/// A visible game keeps the session; only a full miss run ends it, and an
/// unknown probe neither counts nor resets.
#[tokio::test(start_paused = true)]
async fn only_consecutive_known_misses_end_a_visible_game() {
    let probe = ScriptedProbe::with_unknowns(&[
        Some(true),
        Some(false),
        Some(true),
        Some(false),
        None,
        Some(false),
        Some(false),
    ]);
    let mut watched = start_watch(&probe).await;
    for _ in 0..6 {
        advance(POLL_INTERVAL).await;
        assert!(watched.registered(), "the game is not gone yet");
    }
    advance(POLL_INTERVAL).await;
    assert!(!watched.registered());
    assert_eq!(
        watched.trainer_rx.try_recv(),
        Ok(TeardownReason::LinkedSessionExit)
    );
    watched.task.await.unwrap();
}

/// The child exited first: dropping the stop sender ends the watch without
/// deregistering or cascading (the finalizer does both).
#[tokio::test(start_paused = true)]
async fn the_finalizer_taking_over_stops_the_watch() {
    let probe = ScriptedProbe::new(&[true]);
    let mut watched = start_watch(&probe).await;
    advance(POLL_INTERVAL).await;
    drop(watched.stop.take());
    settle().await;
    assert!(watched.task.is_finished());
    assert!(watched.registered(), "the watch never deregistered");
    assert_eq!(
        watched.trainer_rx.try_recv(),
        Err(broadcast::error::TryRecvError::Empty)
    );
    assert!(
        watched.cascade.claim(),
        "the cascade is still the finalizer's"
    );
}

/// A cascade already claimed by the finalizer is not sent again when the
/// watch ends the session.
#[tokio::test(start_paused = true)]
async fn a_claimed_cascade_is_not_sent_twice() {
    let probe = ScriptedProbe::new(&[true, false]);
    let mut watched = start_watch(&probe).await;
    assert!(watched.cascade.claim(), "the finalizer cascaded first");
    for _ in 0..=EXIT_MISS_THRESHOLD {
        advance(POLL_INTERVAL).await;
    }
    assert!(!watched.registered(), "the watch still deregisters");
    assert_eq!(
        watched.trainer_rx.try_recv(),
        Err(broadcast::error::TryRecvError::Empty)
    );
    watched.task.await.unwrap();
}
