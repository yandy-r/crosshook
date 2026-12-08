//! Simulator tests (`#[gpui::test]`): the launch flows in the real shell, over a fake launch
//! service and a fake prefix-dependency service.
//!
//! Scenarios from the YAN-803 test plan: warnings confirm, gate install success and failure,
//! log replay into separate game and trainer streams, reset (only after confirmation, only
//! the profile's own sessions), and stream events reaching the panel.

use std::cell::RefCell;
use std::future::ready;
use std::rc::Rc;
use std::time::Duration;

use crosshook_view_model::launch::preview::Severity;
use crosshook_view_model::launch::{
    DependencyState, DependencyStatus, GateScope, GateState, InstallCompletion, LaunchAction,
    LaunchContext, LaunchMethod, LaunchStatus, LaunchWarning, PipelineProfile, RepairStatus,
    RestoreState, ValidationOutcome,
};
use crosshook_view_model::library::{RunningSession, SessionId};
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use crosshook_widgets::theme::Theme;
use futures_util::stream::StreamExt as _;
use gpui::{px, size, Entity, TestAppContext, VisualTestContext};
use tokio::sync::mpsc;

use super::{pipeline, LaunchFlow, LaunchHost};
use crate::bridge::{
    DepGatePort, InstallFeed, InstallUpdate, LaunchPort, LaunchTarget, LocalFuture, LogUpdate,
    SessionFeed, SessionUpdate, StartedLaunch,
};
use crate::platform::clipboard::MemoryClipboard;
use crate::screens::console::Console;
use crate::shell::layout::{LayoutLimits, LayoutPrefs};
use crate::shell::{Shell, ShellHost, ShellLaunchHost};

const PROFILE: &str = "Synthetic Quest";
const PREFIX: &str = "/pfx/quest";

#[derive(Default)]
struct Backend {
    calls: Vec<String>,
    /// Packages the dependency status reports missing.
    missing: Vec<String>,
    /// The install request fails with this error.
    install_error: Option<ServiceError>,
    /// Warnings the next start returns.
    warnings: Vec<LaunchWarning>,
    /// Senders of started sessions' streams, in start order.
    sessions: Vec<mpsc::UnboundedSender<SessionUpdate>>,
    install: Option<mpsc::UnboundedSender<InstallUpdate>>,
    starts: u32,
    /// Hold the next repair-status reply until the test sends it.
    hold_repair: bool,
    held_repair: Option<tokio::sync::oneshot::Sender<()>>,
    /// The repair-status reply; `None` reports a clean prefix.
    repair_reply: Option<RepairStatus>,
    /// The dry-run result; `None` fails it.
    preview: Option<crate::bridge::DryRun>,
    /// The next target loads fail.
    fail_target: bool,
}

#[derive(Clone, Default)]
struct Fake(Rc<RefCell<Backend>>);

impl Fake {
    fn log(&self, call: impl Into<String>) {
        self.0.borrow_mut().calls.push(call.into());
    }

    fn calls(&self) -> Vec<String> {
        self.0.borrow().calls.clone()
    }
}

fn target() -> LaunchTarget {
    LaunchTarget {
        context: LaunchContext::new(PROFILE, LaunchMethod::ProtonRun, true),
        pipeline: PipelineProfile {
            game_executable_path: "/games/quest.exe".into(),
            prefix_path: PREFIX.into(),
            proton_path: "/proton".into(),
            steam_app_id: String::new(),
            trainer_path: "/trainers/quest.exe".into(),
            enabled_optimizations: 0,
        },
        gate: GateScope {
            profile_name: PROFILE.into(),
            prefix_path: PREFIX.into(),
            required_packages: vec!["vcrun2019".into()],
            auto_install: false,
        },
    }
}

impl LaunchPort for Fake {
    fn load_target(&self, name: String) -> LocalFuture<Result<LaunchTarget, ServiceError>> {
        self.log(format!("target {name}"));
        if self.0.borrow().fail_target {
            return Box::pin(ready(Err(ServiceError::new(
                ServiceErrorKind::Validation { field: "profile" },
                "unreadable",
            ))));
        }
        Box::pin(ready(Ok(target())))
    }
    fn offline_readiness(&self, name: String) -> LocalFuture<Result<Vec<String>, ServiceError>> {
        self.log(format!("readiness {name}"));
        Box::pin(ready(Ok(Vec::new())))
    }
    fn validate(&self, name: String, action: LaunchAction) -> LocalFuture<ValidationOutcome> {
        self.log(format!("validate {name} {action:?}"));
        Box::pin(ready(ValidationOutcome::Passed))
    }
    fn start(
        &self,
        name: String,
        action: LaunchAction,
    ) -> LocalFuture<Result<StartedLaunch, String>> {
        self.log(format!("start {name} {action:?}"));
        let (tx, rx) = mpsc::unbounded_channel();
        let mut backend = self.0.borrow_mut();
        backend.starts += 1;
        backend.sessions.push(tx);
        let session = SessionId::new(format!("session-{}", backend.starts));
        let warnings = std::mem::take(&mut backend.warnings);
        let feed = SessionFeed::new(
            futures_util::stream::unfold(
                rx,
                |mut rx| async move { rx.recv().await.map(|u| (u, rx)) },
            )
            .boxed_local(),
        );
        Box::pin(ready(Ok(StartedLaunch {
            session,
            feed,
            warnings,
        })))
    }
    fn preview(&self, name: String) -> LocalFuture<Result<crate::bridge::DryRun, ServiceError>> {
        self.log(format!("preview {name}"));
        let preview = self.0.borrow().preview.clone();
        Box::pin(ready(preview.ok_or_else(|| {
            ServiceError::new(
                ServiceErrorKind::Validation { field: "launch" },
                "/home/user/secret path",
            )
        })))
    }
    fn reset_sessions(&self, name: String) -> LocalFuture<Result<usize, ServiceError>> {
        self.log(format!("reset {name}"));
        Box::pin(ready(Ok(1)))
    }
    fn running_sessions(&self) -> LocalFuture<Result<(Vec<RunningSession>, u64), ServiceError>> {
        Box::pin(ready(Ok((Vec::new(), 0))))
    }
}

impl DepGatePort for Fake {
    fn repair_status(
        &self,
        _profile: String,
        prefix: String,
    ) -> LocalFuture<Result<RepairStatus, ServiceError>> {
        self.log(format!("repair-status {prefix}"));
        let mut backend = self.0.borrow_mut();
        if backend.hold_repair {
            let (tx, rx) = tokio::sync::oneshot::channel();
            backend.held_repair = Some(tx);
            return Box::pin(async move {
                rx.await.ok();
                Ok(RepairStatus::default())
            });
        }
        Box::pin(ready(Ok(backend.repair_reply.clone().unwrap_or_default())))
    }
    fn dependency_status(
        &self,
        profile: String,
        prefix: String,
    ) -> LocalFuture<Result<Vec<DependencyStatus>, ServiceError>> {
        self.log(format!("deps {profile} {prefix}"));
        let missing = self.0.borrow().missing.clone();
        let statuses = ["vcrun2019"]
            .into_iter()
            .map(|package| DependencyStatus {
                package_name: package.into(),
                state: if missing.iter().any(|m| m == package) {
                    DependencyState::Missing
                } else {
                    DependencyState::Installed
                },
            })
            .collect();
        Box::pin(ready(Ok(statuses)))
    }
    fn start_install(
        &self,
        profile: String,
        prefix: String,
        packages: Vec<String>,
    ) -> LocalFuture<Result<InstallFeed, ServiceError>> {
        self.log(format!("install {profile} {prefix} {}", packages.join(",")));
        if let Some(error) = self.0.borrow_mut().install_error.take() {
            return Box::pin(ready(Err(error)));
        }
        let (tx, rx) = mpsc::unbounded_channel();
        self.0.borrow_mut().install = Some(tx);
        let feed = InstallFeed::new(
            "job-1".into(),
            futures_util::stream::unfold(
                rx,
                |mut rx| async move { rx.recv().await.map(|u| (u, rx)) },
            )
            .boxed_local(),
        );
        Box::pin(ready(Ok(feed)))
    }
    fn repair(
        &self,
        _profile: String,
        prefix: String,
    ) -> LocalFuture<Result<RepairStatus, ServiceError>> {
        self.log(format!("repair {prefix}"));
        Box::pin(ready(Ok(RepairStatus::default())))
    }
}

struct Opened<'a> {
    shell: Entity<Shell>,
    flow: Entity<LaunchFlow>,
    console: Entity<Console>,
    cx: &'a mut VisualTestContext,
    fake: Fake,
    clipboard: Rc<MemoryClipboard>,
}

fn open(cx: &mut TestAppContext) -> Opened<'_> {
    cx.update(|cx| {
        gpui_component::init(cx);
        Theme::set_global(Theme::default(), cx);
        crosshook_widgets::focus::bind_keys(cx);
        crosshook_widgets::overlay::bind_keys(cx);
        crosshook_widgets::r#virtual::bind_keys(cx);
        crosshook_widgets::form::bind_keys(cx);
        crate::shell::actions::bind_keys(cx);
    });
    let fake = Fake::default();
    let port = Rc::new(fake.clone());
    let clipboard = Rc::new(MemoryClipboard::default());
    let host = ShellHost {
        prefs: LayoutPrefs {
            sidebar_collapsed: false,
            inspector_width: 320,
            console_drawer_height: 280,
        },
        limits: LayoutLimits {
            inspector_width: (240, 640),
            console_drawer_height: (120, 800),
        },
        persist: Rc::new(|_| {}),
        open_classic: Rc::new(|_, _, _| {}),
        detail: "test".into(),
        library: None,
        hero: None,
        launch: Some(ShellLaunchHost {
            flow: LaunchHost {
                launch: port.clone(),
                gate: port,
                prefix_deps: None,
                events: Rc::new(|_| gpui::Task::ready(())),
                clipboard: clipboard.clone(),
            },
            console_collapsed: true,
            persist_console: Rc::new(|_, _| {}),
            clipboard: clipboard.clone(),
        }),
        settings: None,
        proton_manager: None,
        community: None,
        health: None,
        compatibility: None,
        discover: None,
        host_tools: None,
        install: None,
        onboarding: None,
        instance_unguarded: false,
        nags: None,
        controller_mode: false,
        collections: None,
        pad_layout: crosshook_widgets::icons::PadLayout::Xbox,
    };
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(host, window, cx));
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    let (flow, console) = shell.read_with(cx, |shell, _| {
        (
            shell.launch_flow().cloned().expect("launch flow"),
            shell.console().clone(),
        )
    });
    flow.update(cx, |flow, cx| flow.set_profile(Some(PROFILE), cx));
    cx.run_until_parked();
    Opened {
        shell,
        flow,
        console,
        cx,
        fake,
        clipboard,
    }
}

impl Opened<'_> {
    fn launch(&mut self, action: LaunchAction) {
        self.flow
            .update(self.cx, |flow, cx| flow.request_launch(action, cx));
        self.cx.run_until_parked();
    }

    fn status(&mut self) -> LaunchStatus {
        self.flow.read_with(self.cx, |flow, cx| {
            flow.panel().read(cx).state().status().clone()
        })
    }

    fn polite(&mut self) -> Option<String> {
        self.shell.read_with(self.cx, Shell::polite_announcement)
    }

    fn expected_pipeline_announcement(&mut self) -> String {
        self.flow.read_with(self.cx, |flow, cx| {
            pipeline::announcement(&flow.panel().read(cx).nodes())
        })
    }

    fn gate(&mut self) -> GateState {
        self.flow
            .read_with(self.cx, |flow, _| flow.gate().state().clone())
    }

    fn send(&mut self, session: usize, update: SessionUpdate) {
        let tx = self.fake.0.borrow().sessions[session].clone();
        tx.send(update).expect("stream open");
        self.cx.run_until_parked();
    }

    fn overlays(&mut self) -> usize {
        self.shell
            .read_with(self.cx, |shell, cx| shell.overlays().depth(cx))
    }
}

fn warning(code: &str) -> LaunchWarning {
    LaunchWarning {
        message: format!("{code} advisory"),
        help: "Check it.".into(),
        severity: Severity::Warning,
        code: Some(code.into()),
    }
}

#[gpui::test]
fn pipeline_summaries_announce_only_launch_status_changes(cx: &mut TestAppContext) {
    let mut o = open(cx);
    assert_eq!(o.polite(), None, "loading a profile is not a launch");
    o.flow.update(o.cx, |flow, cx| {
        flow.panel().update(cx, |_, cx| cx.notify());
    });
    o.cx.run_until_parked();
    assert_eq!(o.polite(), None, "redundant navigation stays quiet");

    o.launch(LaunchAction::Game);
    o.cx.executor().advance_clock(Duration::from_millis(500));
    o.cx.run_until_parked();
    assert_eq!(o.polite(), Some(o.expected_pipeline_announcement()));

    o.send(
        0,
        SessionUpdate::Exited {
            code: Some(0),
            signal: None,
        },
    );
    o.cx.executor().advance_clock(Duration::from_millis(500));
    o.cx.run_until_parked();
    assert_eq!(o.polite(), Some(o.expected_pipeline_announcement()));
}

#[gpui::test]
fn switching_profiles_during_a_launch_does_not_announce_the_reset(cx: &mut TestAppContext) {
    let mut o = open(cx);
    o.launch(LaunchAction::Game);
    o.cx.executor().advance_clock(Duration::from_millis(500));
    o.cx.run_until_parked();
    assert!(o.polite().is_some(), "the launch itself is announced");
    // The fake's summaries can repeat, so forget the last text to see whether the gate speaks.
    o.flow.update(o.cx, |flow, cx| {
        flow.announced.clear();
        flow.set_profile(Some("Other Quest"), cx);
    });
    o.cx.executor().advance_clock(Duration::from_millis(500));
    o.cx.run_until_parked();
    let spoken = o.flow.read_with(o.cx, |flow, _| flow.announced.clone());
    assert_eq!(spoken, "", "a profile switch stays quiet");
}

#[gpui::test]
fn a_game_launch_runs_gate_validation_and_start_through_the_service(cx: &mut TestAppContext) {
    let mut o = open(cx);
    o.launch(LaunchAction::Game);
    assert_eq!(
        o.fake.calls(),
        [
            format!("target {PROFILE}"),
            format!("preview {PROFILE}"),
            format!("repair-status {PREFIX}"),
            format!("deps {PROFILE} {PREFIX}"),
            format!("validate {PROFILE} Game"),
            format!("start {PROFILE} Game"),
        ]
    );
    assert!(matches!(o.status(), LaunchStatus::Running { .. }));
    assert_eq!(o.flow.read_with(o.cx, |f, _| f.live_streams()), 1);

    o.send(
        0,
        SessionUpdate::Exited {
            code: Some(0),
            signal: None,
        },
    );
    assert!(matches!(
        o.status(),
        LaunchStatus::Exited { code: Some(0), .. }
    ));
}

#[gpui::test]
fn warnings_show_until_confirmed(cx: &mut TestAppContext) {
    let mut o = open(cx);
    o.fake.0.borrow_mut().warnings = vec![warning("low_disk_space"), warning("offline")];
    o.launch(LaunchAction::Game);
    let shown = o.flow.read_with(o.cx, |f, _| f.warnings().shown().len());
    assert_eq!(shown, 2);
    o.flow.update(o.cx, super::LaunchFlow::confirm_warnings);
    assert!(!o.flow.read_with(o.cx, |f, _| f.warnings().is_pending()));
}

#[gpui::test]
fn the_gate_installs_missing_packages_then_launches(cx: &mut TestAppContext) {
    let mut o = open(cx);
    o.fake.0.borrow_mut().missing = vec!["vcrun2019".into()];
    o.launch(LaunchAction::Game);
    assert!(matches!(o.gate(), GateState::Missing { .. }));
    assert_eq!(o.overlays(), 1, "the gate modal is open");

    o.flow.update(o.cx, |f, cx| {
        f.gate_intent(
            crosshook_view_model::launch::GateIntent::InstallDependencies,
            cx,
        );
    });
    o.cx.run_until_parked();
    assert!(matches!(o.gate(), GateState::Installing { .. }));
    let install = o.fake.0.borrow().install.clone().expect("install started");
    install
        .send(InstallUpdate::Log(LogUpdate::Lines(vec![
            "Executing w_do_call vcrun2019".into(),
        ])))
        .unwrap();
    o.cx.run_until_parked();
    let tail = o.flow.read_with(o.cx, |f, _| {
        let log = f.install_log().expect("install output").clone();
        log.flush();
        log.read(|r| r.shown(0).map(|l| l.text.to_string()))
    });
    assert_eq!(tail.as_deref(), Some("Executing w_do_call vcrun2019"));

    o.fake.0.borrow_mut().missing.clear();
    let completion = InstallCompletion {
        job_id: "job-1".into(),
        profile_name: PROFILE.into(),
        prefix_path: PREFIX.into(),
        install_succeeded: true,
        restore_state: RestoreState::NotRequired,
        restore_error: None,
    };
    install
        .send(InstallUpdate::Completed(InstallCompletion {
            job_id: "foreign-job".into(),
            ..completion.clone()
        }))
        .unwrap();
    o.cx.run_until_parked();
    assert!(matches!(o.gate(), GateState::Installing { .. }));
    assert_eq!(o.overlays(), 1, "the gate still awaits its own install");

    install.send(InstallUpdate::Completed(completion)).unwrap();
    o.cx.run_until_parked();
    assert_eq!(o.gate(), GateState::Idle);
    assert_eq!(o.overlays(), 0, "the gate modal closed");
    assert!(o
        .fake
        .calls()
        .contains(&format!("install {PROFILE} {PREFIX} vcrun2019")));
    assert_eq!(
        o.fake.calls().last().map(String::as_str),
        Some(format!("start {PROFILE} Game").as_str())
    );
}

#[gpui::test]
fn a_failed_install_keeps_the_modal_and_launches_nothing(cx: &mut TestAppContext) {
    let mut o = open(cx);
    {
        let mut backend = o.fake.0.borrow_mut();
        backend.missing = vec!["vcrun2019".into()];
        backend.install_error = Some(ServiceError::new(
            ServiceErrorKind::Conflict,
            "dependency install already running for /pfx/quest",
        ));
    }
    o.launch(LaunchAction::Game);
    o.flow.update(o.cx, |f, cx| {
        f.gate_intent(
            crosshook_view_model::launch::GateIntent::InstallDependencies,
            cx,
        );
    });
    o.cx.run_until_parked();
    assert!(matches!(o.gate(), GateState::Missing { .. }));
    assert!(!o.fake.calls().iter().any(|c| c.starts_with("start")));
    assert!(o.overlays() >= 1, "the modal stays for another choice");
    assert_eq!(
        super::install_error_text(crate::bridge::InstallRefusal::Busy),
        "Another job is using this prefix. Try again when it finishes."
    );

    // Skip launches anyway.
    o.flow.update(o.cx, |f, cx| {
        f.gate_intent(crosshook_view_model::launch::GateIntent::Skip, cx);
    });
    o.cx.run_until_parked();
    assert_eq!(
        o.fake.calls().last().map(String::as_str),
        Some(format!("start {PROFILE} Game").as_str())
    );
}

#[gpui::test]
fn game_and_trainer_logs_stay_in_their_streams(cx: &mut TestAppContext) {
    let mut o = open(cx);
    o.launch(LaunchAction::Game);
    o.launch(LaunchAction::Trainer);
    assert!(
        o.fake.calls().contains(&format!("readiness {PROFILE}")),
        "a trainer checks offline readiness"
    );
    for i in 0..10 {
        o.send(
            0,
            SessionUpdate::Log(LogUpdate::Lines(vec![format!("game {i}")])),
        );
        o.send(
            1,
            SessionUpdate::Log(LogUpdate::Lines(vec![format!("trainer {i}")])),
        );
    }
    let (game, trainer) = o.console.read_with(o.cx, |c, _| {
        let text = |id: &str| {
            let ring = c.log(&SessionId::new(id)).expect("ring").clone();
            ring.flush();
            ring.read(|r| {
                (0..r.shown_len())
                    .filter_map(|i| r.shown(i))
                    .map(|l| l.text.to_string())
                    .collect::<Vec<_>>()
            })
        };
        (text("session-1"), text("session-2"))
    });
    assert_eq!(game.len(), 10);
    assert_eq!(trainer.len(), 10);
    assert!(game.iter().all(|l| l.starts_with("game")));
    assert!(trainer.iter().all(|l| l.starts_with("trainer")));
}

#[gpui::test]
fn reset_asks_first_and_cancels_only_this_profiles_sessions(cx: &mut TestAppContext) {
    let mut o = open(cx);
    o.launch(LaunchAction::Game);

    // Declined: nothing is reset.
    o.flow.update(o.cx, super::LaunchFlow::request_reset);
    o.cx.run_until_parked();
    assert_eq!(o.overlays(), 1);
    o.cx.simulate_keystrokes("escape");
    o.cx.run_until_parked();
    assert!(!o.fake.calls().iter().any(|c| c.starts_with("reset")));
    assert!(matches!(o.status(), LaunchStatus::Running { .. }));

    // Confirmed (after the arming delay): the profile's own sessions only.
    o.flow.update(o.cx, super::LaunchFlow::request_reset);
    o.cx.run_until_parked();
    o.cx.executor().advance_clock(Duration::from_secs(1));
    o.cx.simulate_keystrokes("tab enter");
    o.cx.run_until_parked();
    let resets: Vec<String> = o
        .fake
        .calls()
        .into_iter()
        .filter(|c| c.starts_with("reset"))
        .collect();
    assert_eq!(resets, [format!("reset {PROFILE}")]);
    assert!(matches!(o.status(), LaunchStatus::Ready));

    // The reset session's late events no longer reach the panel; the console still shows
    // its output.
    o.send(
        0,
        SessionUpdate::Log(LogUpdate::Lines(vec!["after reset".into()])),
    );
    o.send(
        0,
        SessionUpdate::Exited {
            code: None,
            signal: Some(15),
        },
    );
    assert!(matches!(o.status(), LaunchStatus::Ready));
    let lines = o.console.read_with(o.cx, |c, _| {
        let ring = c.log(&SessionId::new("session-1")).expect("ring").clone();
        ring.flush();
        ring.read(crosshook_widgets::r#virtual::LogRing::shown_len)
    });
    assert_eq!(lines, 1);
}

#[gpui::test]
fn escape_during_an_install_keeps_the_gate_modal(cx: &mut TestAppContext) {
    let mut o = open(cx);
    o.fake.0.borrow_mut().missing = vec!["vcrun2019".into()];
    o.launch(LaunchAction::Game);
    o.flow.update(o.cx, |f, cx| {
        f.gate_intent(
            crosshook_view_model::launch::GateIntent::InstallDependencies,
            cx,
        );
    });
    o.cx.run_until_parked();
    assert!(matches!(o.gate(), GateState::Installing { .. }));

    o.cx.simulate_keystrokes("escape");
    o.cx.run_until_parked();
    assert!(
        matches!(o.gate(), GateState::Installing { .. }),
        "an install cannot be cancelled"
    );
    assert_eq!(
        o.overlays(),
        1,
        "the modal opens again while the install runs"
    );
    assert!(!o.fake.calls().iter().any(|c| c.starts_with("start")));
}

#[gpui::test]
fn a_launch_requested_while_the_profile_loads_runs_once_it_arrives(cx: &mut TestAppContext) {
    let o = open(cx);
    o.flow.update(o.cx, |f, cx| {
        f.set_profile(Some("Other Quest"), cx);
        f.request_launch(LaunchAction::Game, cx);
    });
    o.cx.run_until_parked();
    assert!(o.fake.calls().contains(&"target Other Quest".to_owned()));
    assert!(
        o.fake.calls().iter().any(|c| c.starts_with("start")),
        "{:?}",
        o.fake.calls()
    );
}

#[gpui::test]
fn a_reset_during_the_gate_check_drops_the_pending_launch(cx: &mut TestAppContext) {
    let mut o = open(cx);
    o.fake.0.borrow_mut().hold_repair = true;
    o.launch(LaunchAction::Game);
    assert!(matches!(o.gate(), GateState::Checking { .. }));
    o.flow.update(o.cx, LaunchFlow::reset);
    o.cx.run_until_parked();
    let held = o
        .fake
        .0
        .borrow_mut()
        .held_repair
        .take()
        .expect("held reply");
    held.send(()).unwrap();
    o.cx.run_until_parked();
    assert_eq!(o.gate(), GateState::Idle);
    assert!(
        !o.fake
            .calls()
            .iter()
            .any(|c| c.starts_with("validate") || c.starts_with("start")),
        "{:?}",
        o.fake.calls()
    );
}

mod gate_restore;
mod live_region;
mod reports;
mod settle;
mod summary;
