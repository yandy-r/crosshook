//! Console bookkeeping: stream separation by session id, eviction, stream loss and collapse.

use super::*;
use crate::testing::Script;

fn id(raw: &str) -> SessionId {
    SessionId::new(raw)
}

fn attached(raw: &str, kind: SessionKind) -> ConsoleIntent {
    ConsoleIntent::Attached {
        id: id(raw),
        kind,
        profile: "Quest".into(),
    }
}

#[test]
fn game_and_trainer_sessions_land_in_their_own_tab() {
    Script::new(ConsoleModel::default())
        .step(attached("g1", SessionKind::Game), [])
        .step(attached("t1", SessionKind::Trainer), [])
        .assert_state(|c| {
            assert_eq!(c.tab_of(&id("g1")), Some(ConsoleTab::Game));
            assert_eq!(c.tab_of(&id("t1")), Some(ConsoleTab::Trainer));
            assert_eq!(c.tab(), ConsoleTab::Trainer, "the newest session is shown");
        })
        .into_inner();
}

#[test]
fn a_launch_keeps_a_collapsed_drawer_collapsed() {
    // Classic keeps the drawer collapsed after log output arrives: the status line reports
    // the session, and only the user's toggle opens the drawer.
    Script::new(ConsoleModel::new(true))
        .step(attached("g1", SessionKind::Game), [])
        .assert_state(|c| {
            assert!(c.is_collapsed(), "a launch does not open the drawer");
            assert_eq!(c.status_text(), "Game running");
        })
        .step(attached("t1", SessionKind::Trainer), [])
        .assert_state(|c| assert!(c.is_collapsed(), "nor does a second session"))
        .step(
            ConsoleIntent::SetCollapsed(false),
            [ConsoleEffect::PersistCollapsed(false)],
        )
        .assert_state(|c| assert!(!c.is_collapsed()))
        .into_inner();
}

#[test]
fn a_launch_keeps_an_expanded_drawer_expanded() {
    Script::new(ConsoleModel::new(false))
        .step(attached("g1", SessionKind::Game), [])
        .assert_state(|c| {
            assert!(
                !c.is_collapsed(),
                "a launch does not collapse a drawer the user left open"
            );
        })
        .into_inner();
}

#[test]
fn a_newer_session_of_the_same_kind_evicts_the_older_ring() {
    Script::new(ConsoleModel::default())
        .step(attached("g1", SessionKind::Game), [])
        .step(attached("t1", SessionKind::Trainer), [])
        .step(
            attached("g2", SessionKind::Game),
            [ConsoleEffect::Evict(id("g1"))],
        )
        .assert_state(|c| {
            assert_eq!(c.tab_of(&id("g1")), None);
            assert_eq!(c.tab_of(&id("t1")), Some(ConsoleTab::Trainer));
        })
        // Re-attaching the same session evicts nothing.
        .step(attached("g2", SessionKind::Game), [])
        .into_inner();
}

#[test]
fn exit_and_lost_streams_update_the_status_line() {
    Script::new(ConsoleModel::default())
        .assert_state(|c| assert_eq!(c.status_text(), "No game running"))
        .step(attached("g1", SessionKind::Game), [])
        .step(attached("t1", SessionKind::Trainer), [])
        .assert_state(|c| assert_eq!(c.status_text(), "Game running · Trainer running"))
        .step(
            ConsoleIntent::Exited {
                id: id("g1"),
                code: Some(0),
                signal: None,
            },
            [],
        )
        .step(ConsoleIntent::StreamEnded(id("g1")), [])
        .step(ConsoleIntent::StreamEnded(id("t1")), [])
        .assert_state(|c| {
            assert_eq!(
                c.session(ConsoleTab::Game).map(|s| s.status),
                Some(StreamStatus::Exited {
                    code: Some(0),
                    signal: None
                }),
                "a normal end after Exited is not a loss"
            );
            assert_eq!(
                c.session(ConsoleTab::Trainer).map(|s| s.status),
                Some(StreamStatus::Lost)
            );
            assert_eq!(
                c.status_text(),
                "Game exited (0) · Trainer output unavailable"
            );
        })
        .into_inner();
}

#[test]
fn events_of_evicted_sessions_are_ignored() {
    Script::new(ConsoleModel::default())
        .step(attached("g1", SessionKind::Game), [])
        .step(
            attached("g2", SessionKind::Game),
            [ConsoleEffect::Evict(id("g1"))],
        )
        .step(ConsoleIntent::StreamEnded(id("g1")), [])
        .assert_state(|c| {
            assert_eq!(
                c.session(ConsoleTab::Game).map(|s| s.status),
                Some(StreamStatus::Live)
            );
        })
        .into_inner();
}

#[test]
fn only_the_users_toggle_is_persisted() {
    Script::new(ConsoleModel::new(false))
        .step(
            ConsoleIntent::SetCollapsed(true),
            [ConsoleEffect::PersistCollapsed(true)],
        )
        .step(ConsoleIntent::SetCollapsed(true), [])
        // A launch neither saves the collapse state nor changes it.
        .step(attached("g1", SessionKind::Game), [])
        .assert_state(|c| assert!(c.is_collapsed()))
        .step(ConsoleIntent::SetCollapsed(true), [])
        .step(
            ConsoleIntent::SetCollapsed(false),
            [ConsoleEffect::PersistCollapsed(false)],
        )
        .step(ConsoleIntent::SelectTab(ConsoleTab::Trainer), [])
        .assert_state(|c| assert_eq!(c.tab(), ConsoleTab::Trainer))
        .into_inner();
}
