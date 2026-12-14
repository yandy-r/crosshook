//! Simulator tests (`#[gpui::test]`): the launch panel on a headless window,
//! fed by a fake launch service: scripted effect results and a fake session
//! event stream standing in for the `LaunchService` broadcast.

/// The launch area's banners (YAN-904), which need the test window and the
/// board's scripted port.
#[cfg(all(test, feature = "test-support"))]
mod banners;

/// Pipeline node labels never break mid-word (YAN-3236).
mod pipeline_labels;

/// The pipeline's accessible names and hover tooltips (YAN-797).
#[cfg(all(test, feature = "test-support"))]
mod pipeline_a11y;

use std::cell::RefCell;
use std::fmt::Write as _;
use std::rc::Rc;

use crosshook_view_model::launch::{
    LaunchAction, LaunchContext, LaunchEffect, LaunchIntent, LaunchMethod, LaunchPhase,
    LaunchStatus, PipelineNode, PipelineNodeId, PipelineNodeStatus, PipelineTone, TrainerState,
    ValidationOutcome,
};
use crosshook_view_model::library::{SessionEvent, SessionId, SessionKind};
use crosshook_widgets::theme::{Theme, ThemeOptions};
use gpui::{
    div, px, size, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _,
    TestAppContext, VisualTestContext, Window,
};
use tokio::sync::broadcast;

use super::pipeline::{self, NodeProbe};
use super::{LaunchPanel, PipelineInputs};
use crate::bridge::{EventSource, SessionUpdate, UiEvent};

const PROFILE: &str = "Synthetic Quest";
/// Deck and desk widths (the shell's acceptance sizes).
const WIDTHS: [(f32, f32); 2] = [(1280.0, 800.0), (1440.0, 900.0)];
const SNAPSHOT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/snapshots/launch_pipeline.txt"
);
/// Pipeline states the layout snapshot draws: each case's name and nodes.
const FIXTURES: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/launch_pipeline_states.json"
));

/// The fake launch service's session stream.
struct FakeStream(broadcast::Receiver<SessionUpdate>);

impl EventSource for FakeStream {
    type Item = SessionUpdate;

    async fn next(&mut self) -> Option<SessionUpdate> {
        self.0.recv().await.ok()
    }
}

type Effects = Rc<RefCell<Vec<LaunchEffect>>>;

fn open(
    cx: &mut TestAppContext,
    method: LaunchMethod,
    reduced_motion: bool,
) -> (Entity<LaunchPanel>, &mut VisualTestContext, Effects) {
    cx.update(|cx| {
        Theme::set_global(
            Theme::new(ThemeOptions {
                reduced_motion,
                ..ThemeOptions::default()
            }),
            cx,
        );
    });
    let effects: Effects = Rc::default();
    let sink = effects.clone();
    let (view, cx) = cx.add_window_view(move |_, cx| {
        LaunchPanel::new(
            LaunchContext::new(PROFILE, method, true),
            PipelineInputs {
                method,
                profile: None,
                preview: None,
                omit: Vec::new(),
            },
            Rc::new(move |batch, _| sink.borrow_mut().extend(batch)),
            cx,
        )
    });
    cx.simulate_resize(size(px(1280.0), px(800.0)));
    cx.run_until_parked();
    (view, cx, effects)
}

fn apply(view: &Entity<LaunchPanel>, cx: &mut VisualTestContext, intent: LaunchIntent) {
    view.update(cx, |panel, cx| panel.apply(intent, cx));
    cx.run_until_parked();
}

fn take(effects: &Effects) -> Vec<LaunchEffect> {
    std::mem::take(&mut effects.borrow_mut())
}

fn phase(view: &Entity<LaunchPanel>, cx: &mut VisualTestContext) -> LaunchPhase {
    view.read_with(cx, |panel, _| panel.state().phase())
}

fn status(view: &Entity<LaunchPanel>, cx: &mut VisualTestContext) -> LaunchStatus {
    view.read_with(cx, |panel, _| panel.state().status().clone())
}

/// Mounts (answers the snapshot request), then runs a launch of `action` to
/// its `Started(session)` result and attaches the fake stream.
fn launch(
    view: &Entity<LaunchPanel>,
    cx: &mut VisualTestContext,
    effects: &Effects,
    action: LaunchAction,
    session: &str,
) -> broadcast::Sender<SessionUpdate> {
    let intent = match action {
        LaunchAction::Game => LaunchIntent::LaunchGame,
        LaunchAction::Trainer => LaunchIntent::LaunchTrainer,
    };
    apply(view, cx, intent);
    let mut generation = 0;
    for effect in take(effects) {
        match effect {
            LaunchEffect::CheckOfflineReadiness { generation: g, .. } => {
                generation = g;
                apply(
                    view,
                    cx,
                    LaunchIntent::ReadinessChecked {
                        generation: g,
                        blocking_reasons: Some(Vec::new()),
                    },
                );
            }
            LaunchEffect::Validate { generation: g, .. } => generation = g,
            other => panic!("unexpected effect {other:?}"),
        }
    }
    take(effects);
    apply(
        view,
        cx,
        LaunchIntent::Validated {
            generation,
            outcome: ValidationOutcome::Passed,
        },
    );
    assert_eq!(take(effects), [LaunchEffect::Start { generation, action }]);
    // Handle-first: the stream exists before the result is applied.
    let (sender, receiver) = broadcast::channel(16);
    view.update(cx, |panel, cx| {
        panel.attach_session(SessionId::new(session), FakeStream(receiver), cx);
    });
    apply(
        view,
        cx,
        LaunchIntent::Started {
            generation,
            result: Ok(SessionId::new(session)),
        },
    );
    sender
}

fn mount(view: &Entity<LaunchPanel>, cx: &mut VisualTestContext, effects: &Effects) {
    assert_eq!(
        take(effects),
        [LaunchEffect::RequestSessionSnapshot { token: 1 }]
    );
    apply(
        view,
        cx,
        LaunchIntent::SessionSnapshot {
            token: 1,
            sessions: Vec::new(),
            seq: 0,
        },
    );
}

#[gpui::test]
fn a_successful_launch_runs_and_exits_from_the_session_stream(cx: &mut TestAppContext) {
    let (view, cx, effects) = open(cx, LaunchMethod::ProtonRun, true);
    mount(&view, cx, &effects);
    let game = launch(&view, cx, &effects, LaunchAction::Game, "game-1");
    assert_eq!(phase(&view, cx), LaunchPhase::WaitingForTrainer);
    assert_eq!(view.read_with(cx, |p, _| p.attached_sessions()), 1);

    game.send(SessionUpdate::Exited {
        code: Some(0),
        signal: None,
    })
    .expect("live stream");
    cx.run_until_parked();
    assert!(matches!(
        status(&view, cx),
        LaunchStatus::Exited { code: Some(0), .. }
    ));
    assert_eq!(
        view.read_with(cx, |p, _| p.attached_sessions()),
        0,
        "the subscription ends at Exited"
    );
}

#[gpui::test]
fn a_blocked_validation_shows_the_issue(cx: &mut TestAppContext) {
    let (view, cx, effects) = open(cx, LaunchMethod::ProtonRun, true);
    mount(&view, cx, &effects);
    apply(&view, cx, LaunchIntent::LaunchGame);
    let [LaunchEffect::Validate { generation, .. }] = take(&effects)[..] else {
        panic!("validate expected");
    };
    apply(
        &view,
        cx,
        LaunchIntent::Validated {
            generation,
            outcome: ValidationOutcome::Blocked(vec![
                crosshook_view_model::launch::preview::ValidationIssue {
                    message: "Game path missing".into(),
                    severity: crosshook_view_model::launch::preview::Severity::Fatal,
                    code: None,
                },
            ]),
        },
    );
    assert!(matches!(status(&view, cx), LaunchStatus::Blocked { .. }));
    assert!(take(&effects).is_empty(), "nothing starts");
}

#[gpui::test]
fn a_crash_carries_its_diagnostic(cx: &mut TestAppContext) {
    let (view, cx, effects) = open(cx, LaunchMethod::ProtonRun, true);
    mount(&view, cx, &effects);
    let game = launch(&view, cx, &effects, LaunchAction::Game, "game-1");
    game.send(SessionUpdate::Log(crate::bridge::LogUpdate::Lines(vec![
        "boom".into(),
    ])))
    .expect("live");
    game.send(SessionUpdate::Diagnostic {
        summary: "Crashed with SIGSEGV".into(),
        report: Box::new(crate::screens::launch::diagnostic_modal::sample_report(
            "Crashed with SIGSEGV",
        )),
    })
    .expect("live");
    game.send(SessionUpdate::Exited {
        code: None,
        signal: Some(11),
    })
    .expect("live");
    cx.run_until_parked();
    assert_eq!(
        status(&view, cx),
        LaunchStatus::Exited {
            session: Some(SessionId::new("game-1")),
            code: None,
            signal: Some(11),
            diagnostic: Some("Crashed with SIGSEGV".into()),
        }
    );
}

#[gpui::test]
fn the_trainer_attaches_and_detaches(cx: &mut TestAppContext) {
    let (view, cx, effects) = open(cx, LaunchMethod::ProtonRun, true);
    mount(&view, cx, &effects);
    let _game = launch(&view, cx, &effects, LaunchAction::Game, "game-1");
    let trainer = launch(&view, cx, &effects, LaunchAction::Trainer, "trainer-1");
    assert_eq!(phase(&view, cx), LaunchPhase::SessionActive);
    assert_eq!(view.read_with(cx, |p, _| p.attached_sessions()), 2);

    trainer
        .send(SessionUpdate::Exited {
            code: Some(0),
            signal: None,
        })
        .expect("live");
    cx.run_until_parked();
    assert!(matches!(
        status(&view, cx),
        LaunchStatus::Running {
            trainer: TrainerState::Exited { .. },
            ..
        }
    ));
    assert_eq!(phase(&view, cx), LaunchPhase::WaitingForTrainer);
}

#[gpui::test]
fn a_registry_exit_ends_the_launch_in_the_frame_it_arrives(cx: &mut TestAppContext) {
    let (view, cx, effects) = open(cx, LaunchMethod::ProtonRun, true);
    mount(&view, cx, &effects);
    let _game = launch(&view, cx, &effects, LaunchAction::Game, "game-1");
    let started = UiEvent::Session(SessionEvent::Started {
        session_id: SessionId::new("game-1"),
        profile_name: Some(PROFILE.into()),
        kind: SessionKind::Game,
        seq: 1,
    });
    view.update(cx, |panel, cx| panel.on_ui_event(&started, cx));

    // The bus event is applied synchronously and marks the view dirty, so
    // the very next frame draws the exited state; no timer is involved.
    let exit = UiEvent::Session(SessionEvent::Exited {
        session_id: SessionId::new("game-1"),
        seq: 2,
    });
    let before = view.read_with(cx, |panel, _| panel.renders);
    view.update(cx, |panel, cx| panel.on_ui_event(&exit, cx));
    assert!(matches!(status(&view, cx), LaunchStatus::Exited { .. }));
    // The update's own effect flush already drew the frame: no timer and no
    // further event was needed.
    assert!(
        view.read_with(cx, |panel, _| panel.renders) > before,
        "the exit re-rendered the panel at once"
    );
    assert!(view.read_with(cx, |panel, _| panel
        .nodes()
        .iter()
        .all(|n| n.status != PipelineNodeStatus::Active)));
}

#[gpui::test]
fn a_reset_drops_the_session_subscriptions(cx: &mut TestAppContext) {
    let (view, cx, effects) = open(cx, LaunchMethod::ProtonRun, true);
    mount(&view, cx, &effects);
    let game = launch(&view, cx, &effects, LaunchAction::Game, "game-1");
    apply(&view, cx, LaunchIntent::Reset);
    assert_eq!(view.read_with(cx, |p, _| p.attached_sessions()), 0);
    assert_eq!(game.receiver_count(), 0, "the stream task is dropped");
}

/// Animation frames the view requests in steady state: one frame is drawn
/// and its callbacks drained first, then the next frame's are counted.
fn requested_frames(view: &Entity<LaunchPanel>, cx: &mut VisualTestContext) -> usize {
    let mut count = 0;
    for _ in 0..2 {
        view.update(cx, |_, cx| cx.notify());
        count = cx.update(|window, cx| {
            let _ = window.draw(cx);
            window.simulate_next_frame(cx)
        });
    }
    count
}

#[gpui::test]
fn reduced_motion_requests_no_animation_frames(cx: &mut TestAppContext) {
    let (view, cx, effects) = open(cx, LaunchMethod::ProtonRun, true);
    mount(&view, cx, &effects);
    apply(&view, cx, LaunchIntent::LaunchGame);
    assert_eq!(phase(&view, cx), LaunchPhase::GameLaunching);
    assert_eq!(requested_frames(&view, cx), 0);
}

#[gpui::test]
fn the_pulse_animates_only_while_a_launch_step_is_in_flight(cx: &mut TestAppContext) {
    let (view, cx, effects) = open(cx, LaunchMethod::ProtonRun, false);
    mount(&view, cx, &effects);
    assert_eq!(requested_frames(&view, cx), 0, "idle: no redraws");
    apply(&view, cx, LaunchIntent::LaunchGame);
    assert!(requested_frames(&view, cx) > 0, "the launching node pulses");
    apply(&view, cx, LaunchIntent::Reset);
    assert_eq!(
        requested_frames(&view, cx),
        0,
        "no active node: redraws stop"
    );
    // A running game keeps an active node, drawn static: no wakeups.
    let _game = launch(&view, cx, &effects, LaunchAction::Game, "game-1");
    assert_eq!(phase(&view, cx), LaunchPhase::WaitingForTrainer);
    assert!(view.read_with(cx, |p, _| p
        .nodes()
        .iter()
        .any(|n| n.status == PipelineNodeStatus::Active)));
    assert_eq!(requested_frames(&view, cx), 0, "running: no redraws");
}

// --- Pipeline snapshots -------------------------------------------------------

/// Draws only the pipeline for one fixture state.
struct PipelineHost {
    nodes: Vec<PipelineNode>,
    probe: NodeProbe,
}

impl Render for PipelineHost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::global(cx).clone();
        div().size_full().p(px(16.0)).child(pipeline::pipeline(
            &theme,
            &self.nodes,
            None,
            None,
            Some(&self.probe),
        ))
    }
}

fn fixture_cases() -> Vec<(String, Vec<PipelineNode>)> {
    let cases: serde_json::Value = serde_json::from_str(FIXTURES).expect("fixture json");
    let id = |s: &str| match s {
        "game" => PipelineNodeId::Game,
        "wine-prefix" => PipelineNodeId::WinePrefix,
        "proton" => PipelineNodeId::Proton,
        "steam" => PipelineNodeId::Steam,
        "trainer" => PipelineNodeId::Trainer,
        "optimizations" => PipelineNodeId::Optimizations,
        "launch" => PipelineNodeId::Launch,
        other => panic!("unknown node {other}"),
    };
    let status = |s: &str| match s {
        "configured" => PipelineNodeStatus::Configured,
        "not-configured" => PipelineNodeStatus::NotConfigured,
        "error" => PipelineNodeStatus::Error,
        "active" => PipelineNodeStatus::Active,
        "complete" => PipelineNodeStatus::Complete,
        other => panic!("unknown status {other}"),
    };
    cases
        .as_array()
        .expect("case list")
        .iter()
        .map(|case| {
            let nodes = case["expected"]
                .as_array()
                .expect("expected nodes")
                .iter()
                .map(|n| PipelineNode {
                    id: id(n["id"].as_str().expect("id")),
                    status: status(n["status"].as_str().expect("status")),
                    detail: n["detail"].as_str().map(str::to_owned),
                    tone: n["tone"].as_str().map(|_| PipelineTone::Waiting),
                })
                .collect();
            (case["name"].as_str().expect("name").to_owned(), nodes)
        })
        .collect()
}

#[gpui::test]
fn pipeline_snapshots_match_for_every_fixture_state_at_deck_and_desk_widths(
    cx: &mut TestAppContext,
) {
    cx.update(|cx| Theme::set_global(Theme::default(), cx));
    let probe = NodeProbe::default();
    let host_probe = probe.clone();
    let (view, cx) = cx.add_window_view(move |_, _| PipelineHost {
        nodes: Vec::new(),
        probe: host_probe,
    });
    let mut text = String::new();
    for (name, nodes) in fixture_cases() {
        for (w, h) in WIDTHS {
            cx.simulate_resize(size(px(w), px(h)));
            probe.borrow_mut().clear();
            let drawn = nodes.clone();
            view.update(cx, |host, cx| {
                host.nodes = drawn;
                cx.notify();
            });
            cx.run_until_parked();
            writeln!(text, "## {name} @ {w}x{h}").expect("write");
            for node in &nodes {
                let bounds = probe
                    .borrow()
                    .get(&node.id)
                    .copied()
                    .expect("node drawn")
                    .node;
                writeln!(
                    text,
                    "{} {:?} {:?} {}x{}+{}+{} {:?}",
                    pipeline::node_key(node.id),
                    node.status,
                    node.tone,
                    f32::from(bounds.size.width).round(),
                    f32::from(bounds.size.height).round(),
                    f32::from(bounds.origin.x).round(),
                    f32::from(bounds.origin.y).round(),
                    pipeline::node_status_text(node),
                )
                .expect("write");
            }
        }
    }
    if std::env::var_os("UPDATE_LAUNCH_SNAPSHOTS").is_some() {
        #[allow(clippy::disallowed_methods)] // test driver writes the approved snapshot
        std::fs::write(SNAPSHOT, &text).expect("write snapshot"); // allow: ui-layering snapshot test fixture
    }
    #[allow(clippy::disallowed_methods)] // test driver reads the approved snapshot
    let approved =
        std::fs::read_to_string(SNAPSHOT) // allow: ui-layering snapshot test fixture
            .expect("missing snapshot; run with UPDATE_LAUNCH_SNAPSHOTS=1 and review it");
    assert_eq!(
        text, approved,
        "pipeline layout changed; review and rerun with UPDATE_LAUNCH_SNAPSHOTS=1"
    );
}
