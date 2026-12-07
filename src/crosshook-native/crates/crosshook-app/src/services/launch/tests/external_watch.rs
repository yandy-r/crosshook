//! External-game watch (YAN-1799): Steam's running App IDs become game
//! sessions on the registry, published as the usual session events.
//!
//! A fake [`RunningAppsSource`] feeds reads; it acknowledges each read when
//! the watch asks for the next change, so every step is applied before the
//! test checks it. No sleeps.

use std::collections::BTreeSet;
use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crosshook_core::launch::{SessionKind, TeardownReason};
use crosshook_core::profile::GameProfile;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::timeout;

use super::super::external::{RunningAppsReader, RunningAppsSource};
use super::helpers::{Harness, Metadata};
use crate::events::{AppEvent, EventReceiver};

const GUARD: Duration = Duration::from_secs(5);

type Read = Option<BTreeSet<String>>;

struct FakeSource {
    reads: mpsc::UnboundedReceiver<Read>,
    acks: mpsc::UnboundedSender<()>,
    state: Arc<Mutex<Read>>,
    /// A read was applied and not yet acknowledged. The watch may drop and
    /// re-create `changed()` (a cancel won the select), so each read is
    /// acknowledged once, by the first `changed()` after it.
    unacked: bool,
}

impl RunningAppsSource for FakeSource {
    async fn changed(&mut self) -> io::Result<()> {
        if std::mem::take(&mut self.unacked) {
            let _ = self.acks.send(());
        }
        match self.reads.recv().await {
            Some(read) => {
                *self.state.lock().unwrap() = read;
                self.unacked = true;
                Ok(())
            }
            None => Err(io::Error::other("source closed")),
        }
    }

    fn reader(&self) -> RunningAppsReader {
        let state = Arc::clone(&self.state);
        Arc::new(move || state.lock().unwrap().clone())
    }
}

/// Test side of the fake: each step returns once the watch applied it.
struct Steam {
    reads: Option<mpsc::UnboundedSender<Read>>,
    acks: mpsc::UnboundedReceiver<()>,
    task: JoinHandle<()>,
}

impl Steam {
    fn start(harness: &Harness) -> Self {
        let (reads_tx, reads) = mpsc::unbounded_channel();
        let (acks, acks_rx) = mpsc::unbounded_channel();
        let source = FakeSource {
            reads,
            acks,
            state: Arc::new(Mutex::new(None)),
            unacked: false,
        };
        let service = harness.service.clone();
        let task = tokio::spawn(async move { service.watch_external_games(source).await });
        Self {
            reads: Some(reads_tx),
            acks: acks_rx,
            task,
        }
    }

    async fn read(&mut self, read: Read) {
        self.reads.as_ref().unwrap().send(read).unwrap();
        timeout(GUARD, self.acks.recv())
            .await
            .expect("watch applied the read")
            .expect("watch alive");
    }

    async fn running(&mut self, ids: &[&str]) {
        self.read(Some(ids.iter().map(|id| (*id).to_string()).collect()))
            .await;
    }

    /// Closes the source; the watch ends every external session and returns.
    async fn close(mut self) {
        self.reads = None;
        timeout(GUARD, self.task)
            .await
            .expect("watch stopped")
            .unwrap();
    }
}

fn save_profile(harness: &Harness, name: &str, app_id: &str) {
    let mut profile = GameProfile::default();
    profile.steam.app_id = app_id.to_string();
    harness.profiles.save(name, &profile).unwrap();
}

fn running_games(harness: &Harness) -> Vec<String> {
    let mut names: Vec<String> = harness
        .service
        .running_sessions_snapshot()
        .sessions
        .into_iter()
        .filter(|session| session.kind == SessionKind::Game)
        .filter_map(|session| session.profile_name)
        .collect();
    names.sort();
    names
}

/// The next session event: `(started, profile_name)`.
async fn next_session_event(rx: &mut EventReceiver) -> (bool, Option<String>) {
    loop {
        match timeout(GUARD, rx.recv())
            .await
            .expect("event")
            .expect("bus open")
        {
            AppEvent::SessionStarted {
                profile_name, kind, ..
            } => {
                assert_eq!(kind, SessionKind::Game);
                return (true, profile_name);
            }
            AppEvent::SessionExited {
                profile_name,
                code,
                signal,
                ..
            } => {
                assert_eq!(
                    (code, signal),
                    (None, None),
                    "external exits carry no status"
                );
                return (false, profile_name);
            }
            _ => {}
        }
    }
}

#[tokio::test]
async fn external_start_and_stop_publish_session_events() {
    let harness = Harness::new(Metadata::Disabled);
    save_profile(&harness, "elden", "1245620");
    let mut rx = harness.events.subscribe();
    let mut steam = Steam::start(&harness);

    steam.running(&[]).await;
    assert!(running_games(&harness).is_empty());

    steam.running(&["1245620"]).await;
    assert_eq!(running_games(&harness), ["elden"]);
    assert_eq!(
        next_session_event(&mut rx).await,
        (true, Some("elden".into()))
    );

    steam.running(&[]).await;
    assert!(running_games(&harness).is_empty());
    assert_eq!(
        next_session_event(&mut rx).await,
        (false, Some("elden".into()))
    );
    steam.close().await;
}

#[tokio::test]
async fn game_already_running_at_start_is_detected() {
    let harness = Harness::new(Metadata::Disabled);
    save_profile(&harness, "elden", "1245620");
    let mut steam = Steam::start(&harness);
    steam.running(&["1245620"]).await;
    assert_eq!(running_games(&harness), ["elden"]);
    steam.close().await;
}

#[tokio::test]
async fn app_without_profile_is_ignored() {
    let harness = Harness::new(Metadata::Disabled);
    save_profile(&harness, "elden", "1245620");
    let mut steam = Steam::start(&harness);
    steam.running(&["570"]).await;
    assert!(running_games(&harness).is_empty());
    steam.close().await;
}

#[tokio::test]
async fn crosshook_launch_is_not_duplicated() {
    let harness = Harness::new(Metadata::Disabled);
    save_profile(&harness, "elden", "1245620");
    let (own, _cancel) = harness
        .service
        .registry()
        .register(SessionKind::Game, "elden");
    let mut steam = Steam::start(&harness);

    steam.running(&["1245620"]).await;
    assert_eq!(running_games(&harness), ["elden"]);
    steam.running(&[]).await;
    assert_eq!(
        running_games(&harness),
        ["elden"],
        "the watch never ends CrossHook's session"
    );
    harness.service.registry().deregister(own);
    steam.close().await;
}

#[tokio::test]
async fn unknown_read_keeps_sessions() {
    let harness = Harness::new(Metadata::Disabled);
    save_profile(&harness, "elden", "1245620");
    let mut steam = Steam::start(&harness);
    steam.running(&["1245620"]).await;
    steam.read(None).await;
    assert_eq!(running_games(&harness), ["elden"]);
    steam.close().await;
}

#[tokio::test]
async fn reset_ends_session_until_steam_reports_a_stop() {
    let harness = Harness::new(Metadata::Disabled);
    save_profile(&harness, "elden", "1245620");
    let mut rx = harness.events.subscribe();
    let mut steam = Steam::start(&harness);
    steam.running(&["1245620"]).await;
    assert_eq!(
        next_session_event(&mut rx).await,
        (true, Some("elden".into()))
    );

    assert_eq!(harness.service.reset_sessions("elden"), 1);
    assert_eq!(
        next_session_event(&mut rx).await,
        (false, Some("elden".into()))
    );
    assert!(running_games(&harness).is_empty());

    // Steam still reports it running (another unrelated write): not re-added.
    steam.running(&["1245620", "570"]).await;
    assert!(running_games(&harness).is_empty());

    // Stopped, then started again: tracked again.
    steam.running(&[]).await;
    steam.running(&["1245620"]).await;
    assert_eq!(running_games(&harness), ["elden"]);
    steam.close().await;
}

#[tokio::test]
async fn stop_cascades_to_linked_trainer() {
    let harness = Harness::new(Metadata::Disabled);
    save_profile(&harness, "elden", "1245620");
    let mut steam = Steam::start(&harness);
    steam.running(&["1245620"]).await;

    let (_trainer, mut trainer_cancel, parent) = harness
        .service
        .registry()
        .register_and_link_to_parent_of_kind(SessionKind::Trainer, "elden", SessionKind::Game);
    assert!(parent.is_some(), "trainer links to the external game");

    steam.running(&[]).await;
    assert_eq!(
        timeout(GUARD, trainer_cancel.recv())
            .await
            .unwrap()
            .unwrap(),
        TeardownReason::LinkedSessionExit
    );
    steam.close().await;
}

#[tokio::test]
async fn closed_source_ends_external_sessions() {
    let harness = Harness::new(Metadata::Disabled);
    save_profile(&harness, "elden", "1245620");
    let mut steam = Steam::start(&harness);
    steam.running(&["1245620"]).await;
    assert_eq!(running_games(&harness), ["elden"]);
    steam.close().await;
    assert!(running_games(&harness).is_empty());
}

/// The `launch-session-changed` payloads Classic and the native UI consume
/// for an external start and stop are the ones a CrossHook launch produces,
/// so both show the profile as Currently Playing and then stopped.
#[tokio::test]
async fn external_sessions_use_the_launch_session_changed_contract() {
    let harness = Harness::new(Metadata::Disabled);
    save_profile(&harness, "elden", "1245620");
    let mut rx = harness.events.subscribe();
    let mut steam = Steam::start(&harness);
    steam.running(&["1245620"]).await;
    steam.running(&[]).await;
    steam.close().await;

    let mut payloads = Vec::new();
    while let Ok(Some(event)) = timeout(Duration::ZERO, rx.recv()).await {
        if let Some(wire) = crate::ipc::sessions::session_changed_event(&event) {
            payloads.push(wire.value());
        }
    }
    assert_eq!(payloads.len(), 2, "{payloads:?}");
    assert_eq!(payloads[0]["kind"], "started");
    assert_eq!(payloads[1]["kind"], "exited");
    for payload in &payloads {
        assert_eq!(payload["profile_name"], "elden");
        assert_eq!(payload["session_kind"], "game");
        assert_eq!(payload["session_id"], payloads[0]["session_id"]);
    }
    assert!(payloads[1]["code"].is_null() && payloads[1]["signal"].is_null());
}

#[tokio::test]
async fn game_still_running_after_crosshook_session_ends_is_picked_up() {
    let harness = Harness::new(Metadata::Disabled);
    save_profile(&harness, "elden", "1245620");
    let (own, _cancel) = harness
        .service
        .registry()
        .register(SessionKind::Game, "elden");
    let mut steam = Steam::start(&harness);
    steam.running(&["1245620"]).await;
    harness.service.registry().deregister(own);
    assert!(running_games(&harness).is_empty());

    // Steam's next write, same running set: the game is tracked now.
    steam.running(&["1245620"]).await;
    assert_eq!(running_games(&harness), ["elden"]);
    steam.close().await;
}

#[tokio::test]
async fn reset_signals_a_linked_trainer_once() {
    let harness = Harness::new(Metadata::Disabled);
    save_profile(&harness, "elden", "1245620");
    let mut rx = harness.events.subscribe();
    let mut steam = Steam::start(&harness);
    steam.running(&["1245620"]).await;
    let (trainer, mut trainer_cancel, parent) = harness
        .service
        .registry()
        .register_and_link_to_parent_of_kind(SessionKind::Trainer, "elden", SessionKind::Game);
    assert!(parent.is_some());

    assert_eq!(harness.service.reset_sessions("elden"), 2);
    // Started (game), started (trainer), then the game's exit.
    loop {
        if let AppEvent::SessionExited { kind, .. } =
            timeout(GUARD, rx.recv()).await.unwrap().unwrap()
        {
            assert_eq!(kind, SessionKind::Game);
            break;
        }
    }
    assert_eq!(
        trainer_cancel.try_recv().unwrap(),
        TeardownReason::UserRequest
    );
    assert!(trainer_cancel.try_recv().is_err(), "signalled once");
    harness.service.registry().deregister(trainer);
    steam.close().await;
}
