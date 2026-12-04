//! The launch area's banners (YAN-904) on a [`LaunchFlow`] with the shell's nag board
//! (`#[gpui::test]`): the platform status strip, the nested-gamescope notice and the launch nags
//! above the launch buttons, their Tab order, the session-only dismissal, the platform re-read
//! when the Launch options tab opens and before a launch, and the idle frame.

use std::cell::RefCell;
use std::future::ready;
use std::rc::Rc;

use crosshook_view_model::hero::HeroTab;
use crosshook_view_model::launch::{
    DependencyState, DependencyStatus, GateScope, LaunchAction, LaunchContext, LaunchMethod,
    LaunchStatus, PipelineProfile, RepairStatus, ValidationOutcome,
};
use crosshook_view_model::library::{RunningSession, SessionId};
use crosshook_view_model::nags::{NagId, NagInputs, PlatformLive};
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use crosshook_widgets::a11y::Announcer;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::overlay::Overlays;
use crosshook_widgets::theme::Theme;
use futures_util::StreamExt as _;
use gpui::{
    div, px, AppContext as _, Bounds, Context, Entity, IntoElement, ParentElement as _, Pixels,
    Render, Role, Styled as _, TestAppContext, Window,
};

use super::{LaunchPanel, PipelineInputs};
use crate::bridge::{
    DepGatePort, InstallFeed, LaunchPort, LaunchTarget, LocalFuture, NagsPort, SessionFeed,
    SessionUpdate, StartedLaunch,
};
use crate::platform::clipboard::{Clipboard, MemoryClipboard};
use crate::screens::console::Console;
use crate::screens::launch::actions;
use crate::screens::launch::flow::{LaunchFlow, LaunchHost};
use crate::screens::nag_board::fake::{inputs, FakePort, Script};
use crate::screens::nag_board::{NagBoard, NagBoardHost};
use crate::testing::{self, Simulator};
use crate::widgets::platform_banner::{
    GAMESCOPE_DISMISS_ID, GAMESCOPE_ID, GAMESCOPE_TEXT, PLATFORM_GAMESCOPE_ID, PLATFORM_STATUS_ID,
};

pub(super) const PROFILE: &str = "Synthetic Quest";
pub(super) const PREFIX: &str = "/pfx/quest";
const UMU: &str = "nag.umu_run";
const UMU_COPY: &str = "nag.umu_run.copy";
const UMU_DISMISS: &str = "nag.umu_run.dismiss";
const DECK: &str = "nag.steam_deck_caveats";
const DECK_DISMISS: &str = "nag.steam_deck_caveats.dismiss";
const GAME: &str = "launch.game";

/// Every call the nag port and the launch runner saw, on one timeline.
pub(super) type Log = Rc<RefCell<Vec<String>>>;

fn log(log: &Log, call: impl Into<String>) {
    log.borrow_mut().push(call.into());
}

/// Draws the launch section the way Hero Detail's Launch options tab does: inside a focus
/// layer, re-rendered whenever the flow changes.
struct Host {
    flow: Entity<LaunchFlow>,
    focus: FocusLayer,
}

impl Render for Host {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let theme = Theme::global(cx).clone();
        let section = actions::build(&self.flow, &theme, &mut self.focus, window, cx);
        let page = div()
            .size_full()
            .flex()
            .flex_col()
            .p(px(16.0))
            .child(section);
        self.focus
            .install(page, |host: &mut Self| &mut host.focus, cx)
    }
}

/// A launch runner that answers at once and logs every call to the shared timeline.
#[derive(Clone)]
pub(super) struct FakeLaunch(pub(super) Log);

impl LaunchPort for FakeLaunch {
    fn load_target(&self, name: String) -> LocalFuture<Result<LaunchTarget, ServiceError>> {
        log(&self.0, format!("target {name}"));
        Box::pin(ready(Ok(target(&name))))
    }
    fn offline_readiness(&self, name: String) -> LocalFuture<Result<Vec<String>, ServiceError>> {
        log(&self.0, format!("readiness {name}"));
        Box::pin(ready(Ok(Vec::new())))
    }
    fn validate(&self, name: String, action: LaunchAction) -> LocalFuture<ValidationOutcome> {
        log(&self.0, format!("validate {name} {action:?}"));
        Box::pin(ready(ValidationOutcome::Passed))
    }
    fn start(
        &self,
        name: String,
        action: LaunchAction,
    ) -> LocalFuture<Result<StartedLaunch, String>> {
        log(&self.0, format!("start {name} {action:?}"));
        // A session whose stream never ends: the test never closes it.
        let feed = SessionFeed::new(futures_util::stream::pending::<SessionUpdate>().boxed_local());
        Box::pin(ready(Ok(StartedLaunch {
            session: SessionId::new(format!("session-{action:?}")),
            feed,
            warnings: Vec::new(),
        })))
    }
    fn preview(&self, name: String) -> LocalFuture<Result<crate::bridge::DryRun, ServiceError>> {
        log(&self.0, format!("preview {name}"));
        Box::pin(ready(Err(ServiceError::new(
            ServiceErrorKind::Validation { field: "launch" },
            "no dry-run on the scripted runner",
        ))))
    }
    fn reset_sessions(&self, name: String) -> LocalFuture<Result<usize, ServiceError>> {
        log(&self.0, format!("reset {name}"));
        Box::pin(ready(Ok(1)))
    }
    fn running_sessions(&self) -> LocalFuture<Result<(Vec<RunningSession>, u64), ServiceError>> {
        Box::pin(ready(Ok((Vec::new(), 0))))
    }
}

impl DepGatePort for FakeLaunch {
    fn repair_status(
        &self,
        _profile: String,
        prefix: String,
    ) -> LocalFuture<Result<RepairStatus, ServiceError>> {
        log(&self.0, format!("repair-status {prefix}"));
        Box::pin(ready(Ok(RepairStatus::default())))
    }
    fn dependency_status(
        &self,
        profile: String,
        prefix: String,
    ) -> LocalFuture<Result<Vec<DependencyStatus>, ServiceError>> {
        log(&self.0, format!("deps {profile} {prefix}"));
        Box::pin(ready(Ok(vec![DependencyStatus {
            package_name: "vcrun2019".into(),
            state: DependencyState::Installed,
        }])))
    }
    fn start_install(
        &self,
        profile: String,
        prefix: String,
        packages: Vec<String>,
    ) -> LocalFuture<Result<InstallFeed, ServiceError>> {
        log(
            &self.0,
            format!("install {profile} {prefix} {}", packages.join(",")),
        );
        Box::pin(ready(Err(ServiceError::new(
            ServiceErrorKind::Unavailable,
            "offline mode is enabled",
        ))))
    }
    fn repair(
        &self,
        _profile: String,
        prefix: String,
    ) -> LocalFuture<Result<RepairStatus, ServiceError>> {
        log(&self.0, format!("repair {prefix}"));
        Box::pin(ready(Ok(RepairStatus::default())))
    }
}

/// A `proton_run` target with everything set, so both launches are allowed.
fn target(name: &str) -> LaunchTarget {
    LaunchTarget {
        context: LaunchContext::new(name, LaunchMethod::ProtonRun, true),
        pipeline: PipelineProfile {
            game_executable_path: "/games/quest.exe".into(),
            prefix_path: PREFIX.into(),
            proton_path: "/proton".into(),
            steam_app_id: String::new(),
            trainer_path: "/trainers/quest.exe".into(),
            enabled_optimizations: 0,
        },
        gate: GateScope {
            profile_name: name.into(),
            prefix_path: PREFIX.into(),
            required_packages: vec!["vcrun2019".into()],
            auto_install: false,
        },
    }
}

/// The scripted nag port, logging each call to the shared timeline too, so the board's reads
/// and the launch runner's calls can be ordered.
struct LoggedNags {
    script: Rc<RefCell<Script>>,
    log: Log,
}

impl NagsPort for LoggedNags {
    fn load(&self) -> LocalFuture<Result<NagInputs, ServiceError>> {
        log(&self.log, "nags load");
        FakePort(self.script.clone()).load()
    }
    fn platform(&self) -> LocalFuture<PlatformLive> {
        log(&self.log, "nags platform");
        FakePort(self.script.clone()).platform()
    }
    fn dismiss(&self, id: NagId) -> LocalFuture<Result<(), ServiceError>> {
        log(&self.log, "nags dismiss");
        FakePort(self.script.clone()).dismiss(id)
    }
    fn reset(&self) -> LocalFuture<Result<(), ServiceError>> {
        log(&self.log, "nags reset");
        FakePort(self.script.clone()).reset()
    }
}

struct Opened {
    sim: Simulator,
    flow: Entity<LaunchFlow>,
    /// The board the flow was given, when it was given one.
    board: Option<Entity<NagBoard>>,
    script: Rc<RefCell<Script>>,
    log: Log,
}

/// Opens the launch section over a flow with (`with_board`) or without the shell's nag board,
/// showing the fixture profile, resolved to `proton_run`. The script reports a gamescope
/// session on every platform read; the first probe did not see one.
fn open(cx: &mut TestAppContext, with_board: bool) -> Opened {
    let script = Rc::new(RefCell::new(Script {
        live: PlatformLive {
            gamescope: true,
            ..PlatformLive::default()
        },
        inputs: inputs(),
        ..Script::default()
    }));
    let timeline: Log = Rc::default();
    let port: Rc<dyn NagsPort> = Rc::new(LoggedNags {
        script: script.clone(),
        log: timeline.clone(),
    });
    let launch = FakeLaunch(timeline.clone());
    let (sim, view) = testing::open_at(cx, (960.0, 600.0), move |_, cx| {
        let announcer = Announcer::new(cx);
        let overlays = Overlays::new(cx).with_announcer(announcer.clone(), cx);
        let board = with_board.then(|| {
            let port = port.clone();
            let overlays = overlays.clone();
            cx.new(|cx| {
                NagBoard::new(
                    NagBoardHost {
                        port,
                        events: None,
                        links: None,
                    },
                    overlays,
                    cx,
                )
            })
        });
        let clipboard: Rc<dyn Clipboard> = Rc::new(MemoryClipboard::default());
        let console = cx.new(|_| Console::new(true, Rc::new(|_, _| {}), clipboard.clone()));
        let host = LaunchHost {
            launch: Rc::new(launch.clone()),
            gate: Rc::new(launch),
            prefix_deps: None,
            events: Rc::new(|_| gpui::Task::ready(())),
            clipboard,
        };
        let flow = cx.new(|cx| {
            let announcer: Rc<dyn crosshook_widgets::overlay::Announcer> = Rc::new(announcer);
            let flow = LaunchFlow::new(host, console, overlays, cx).with_announcer(announcer);
            match board {
                Some(board) => flow.with_nags(board, cx),
                None => flow,
            }
        });
        cx.new(|cx| {
            cx.observe(&flow, |_, _, cx| cx.notify()).detach();
            Host {
                flow,
                focus: FocusLayer::new("launch-banners", cx),
            }
        })
    })
    .expect("open the launch area");
    let (flow, board) = view.read_with(cx, |host, cx| {
        let board = host.flow.read(cx).nags().cloned();
        (host.flow.clone(), board)
    });
    flow.update(cx, |flow, cx| flow.set_profile(Some(PROFILE), cx));
    cx.run_until_parked();
    sim.render(cx);
    Opened {
        sim,
        flow,
        board,
        script,
        log: timeline,
    }
}

impl Opened {
    /// Hero Detail's shown tab, as the shell's hero observer reports it to the flow.
    fn hero_tab(&self, cx: &mut TestAppContext, tab: Option<HeroTab>) {
        self.flow
            .update(cx, |flow, cx| flow.hero_tab_changed(tab, cx));
        self.sim.render(cx);
    }

    /// Replaces the panel's pipeline inputs with a launch resolved to `method`, as a target
    /// of that method would.
    fn set_method(&self, cx: &mut TestAppContext, method: LaunchMethod) {
        let panel = self.flow.read_with(cx, |flow, _| flow.panel().clone());
        panel.update(cx, |panel: &mut LaunchPanel, cx| {
            let inputs = PipelineInputs {
                method,
                ..panel.inputs().clone()
            };
            panel.set_inputs(inputs, cx);
        });
        self.sim.render(cx);
    }

    fn launch(&self, cx: &mut TestAppContext, action: LaunchAction) {
        self.flow
            .update(cx, |flow, cx| flow.request_launch(action, cx));
        cx.run_until_parked();
        self.sim.render(cx);
    }

    fn status(&self, cx: &mut TestAppContext) -> LaunchStatus {
        self.flow.read_with(cx, |flow, cx| {
            flow.panel().read(cx).state().status().clone()
        })
    }

    fn calls(&self) -> Vec<&'static str> {
        self.script.borrow().calls.clone()
    }

    fn timeline(&self) -> Vec<String> {
        self.log.borrow().clone()
    }
}

/// The top and bottom edges of `bounds`, in window pixels.
fn edges(bounds: Bounds<Pixels>) -> (f32, f32) {
    let top = f32::from(bounds.origin.y);
    (top, top + f32::from(bounds.size.height))
}

#[gpui::test]
fn the_launch_area_draws_platform_status_then_gamescope_then_nags(cx: &mut TestAppContext) {
    let o = open(cx, true);
    // After the first probe alone: the strip and the nags; the probe saw no gamescope
    // session, so no notice yet.
    assert_eq!(o.calls(), ["load"], "the board probes once on mount");
    assert_eq!(
        o.sim.find(cx, PLATFORM_STATUS_ID).role(),
        Some(Role::Status)
    );
    assert!(o.sim.try_find(cx, GAMESCOPE_ID).is_none());
    assert_eq!(o.sim.find(cx, UMU).role(), Some(Role::Status));

    // The Launch options tab opens: the live facts are re-read, the notice rises.
    o.hero_tab(cx, Some(HeroTab::LaunchOptions));
    assert_eq!(o.calls(), ["load", "platform"]);
    assert_eq!(
        o.sim.find(cx, PLATFORM_STATUS_ID).role(),
        Some(Role::Status)
    );
    assert_eq!(
        o.sim.find(cx, PLATFORM_GAMESCOPE_ID).label(),
        Some("Inside gamescope")
    );
    let notice = o.sim.find(cx, GAMESCOPE_ID);
    assert_eq!(notice.role(), Some(Role::Alert));
    assert_eq!(notice.label(), Some(GAMESCOPE_TEXT));
    assert_eq!(
        o.sim.find(cx, UMU).role(),
        Some(Role::Status),
        "a proton_run launch runs through umu"
    );
    assert_eq!(o.sim.find(cx, DECK).role(), Some(Role::Status));

    // In show order, each above the next and all above the launch buttons.
    let status = edges(o.sim.find(cx, PLATFORM_STATUS_ID).bounds());
    let notice = edges(o.sim.find(cx, GAMESCOPE_ID).bounds());
    let umu = edges(o.sim.find(cx, UMU).bounds());
    let deck = edges(o.sim.find(cx, DECK).bounds());
    let game = edges(o.sim.find(cx, GAME).bounds());
    assert!(
        status.1 <= notice.0 && notice.1 <= umu.0 && umu.1 <= deck.0 && deck.1 <= game.0,
        "status {status:?}, notice {notice:?}, umu {umu:?}, deck {deck:?}, game {game:?}"
    );

    // Tab reaches the gamescope Dismiss, the nag actions, then Launch Game.
    for id in [
        GAMESCOPE_DISMISS_ID,
        UMU_COPY,
        UMU_DISMISS,
        DECK_DISMISS,
        GAME,
    ] {
        o.sim.tap_key(cx, "tab");
        assert_eq!(
            o.sim.find(cx, id).focused(),
            Some(true),
            "Tab order at {id}"
        );
    }

    // While the next profile's target loads, nothing method-dependent shows: one frame,
    // drawn before the load's task runs, has no umu nag (it was on screen in the frame
    // before, which is what makes this a fresh frame), so a steam_applaunch profile never
    // flashes it. Once the target answers, the method is resolved again.
    assert_eq!(o.sim.find(cx, UMU).role(), Some(Role::Status));
    o.flow
        .update(cx, |flow, cx| flow.set_profile(Some("Other Quest"), cx));
    cx.update_window(o.sim.window(), |_, window, cx| {
        window.refresh();
        let _ = window.draw(cx);
    })
    .expect("the launch area's window is open");
    assert!(!o.flow.read_with(cx, LaunchFlow::can_launch_game));
    assert!(
        o.sim.try_find(cx, UMU).is_none(),
        "no umu nag before the target resolved"
    );
    assert_eq!(
        o.sim.find(cx, DECK).role(),
        Some(Role::Status),
        "the Deck nag does not depend on the method"
    );
    o.sim.render(cx);
    assert!(o.flow.read_with(cx, LaunchFlow::can_launch_game));
    assert_eq!(
        o.sim.find(cx, UMU).role(),
        Some(Role::Status),
        "the scripted runner resolves every target to proton_run"
    );

    // A launch that does not run through umu: no umu banner; the Deck nag stays.
    o.set_method(cx, LaunchMethod::SteamApplaunch);
    assert!(o.sim.try_find(cx, UMU).is_none());
    assert_eq!(o.sim.find(cx, DECK).role(), Some(Role::Status));
    assert_eq!(
        o.sim.find(cx, GAMESCOPE_ID).role(),
        Some(Role::Alert),
        "the notice does not depend on the method"
    );
    assert_eq!(
        o.calls(),
        ["load", "platform"],
        "showing and switching profiles read nothing"
    );

    // Without a board none of it renders, the port is never asked, and the launch buttons
    // are as before.
    let bare = open(cx, false);
    assert!(bare.board.is_none());
    for id in [PLATFORM_STATUS_ID, GAMESCOPE_ID, UMU, DECK] {
        assert!(bare.sim.try_find(cx, id).is_none(), "{id} without a board");
    }
    let game = bare.sim.find(cx, GAME);
    assert_eq!(game.role(), Some(Role::Button));
    assert_eq!(game.label(), Some("Launch Game"));
    assert!(bare.calls().is_empty(), "no board, no port call");
}

#[gpui::test]
fn dismissing_the_gamescope_notice_is_session_only(cx: &mut TestAppContext) {
    let o = open(cx, true);
    o.hero_tab(cx, Some(HeroTab::LaunchOptions));
    assert_eq!(o.sim.find(cx, GAMESCOPE_ID).role(), Some(Role::Alert));

    // The click hides the notice in the frame after it, writes nothing, and keeps the strip.
    o.sim.click(cx, GAMESCOPE_DISMISS_ID);
    assert!(
        o.sim.try_find(cx, GAMESCOPE_ID).is_none(),
        "hidden in the frame after the click"
    );
    assert!(
        o.sim.try_find(cx, GAMESCOPE_DISMISS_ID).is_none(),
        "its control went with it"
    );
    assert!(
        !o.calls().contains(&"dismiss"),
        "session-only: the service is not asked to persist it"
    );
    assert!(o.script.borrow().dismissed.is_empty());
    assert!(!o.timeline().iter().any(|c| c == "nags dismiss"));
    assert!(
        o.sim.try_find(cx, PLATFORM_STATUS_ID).is_some(),
        "the status strip stays"
    );

    // The next re-read keeps it hidden: the live flag still reports the session, and the strip
    // still lists the fact. The board's own re-read first, then the tab away and back.
    let board = o.board.clone().expect("the flow was given the board");
    board.update(cx, NagBoard::refresh_platform);
    o.sim.render(cx);
    assert_eq!(o.calls(), ["load", "platform", "platform"]);
    assert!(o.script.borrow().live.gamescope, "the session is still on");
    assert!(o.sim.try_find(cx, GAMESCOPE_ID).is_none(), "stays hidden");
    assert_eq!(
        o.sim.find(cx, PLATFORM_GAMESCOPE_ID).label(),
        Some("Inside gamescope")
    );
    o.hero_tab(cx, Some(HeroTab::Overview));
    o.hero_tab(cx, Some(HeroTab::LaunchOptions));
    assert_eq!(o.calls(), ["load", "platform", "platform", "platform"]);
    assert!(o.sim.try_find(cx, GAMESCOPE_ID).is_none(), "stays hidden");
    assert_eq!(
        o.sim.find(cx, PLATFORM_STATUS_ID).role(),
        Some(Role::Status),
        "the status strip stays"
    );
}

#[gpui::test]
fn launch_refreshes_the_platform_facts_before_starting(cx: &mut TestAppContext) {
    let o = open(cx, true);
    // Forget the mount's probe and the target load: the launch's own timeline starts here.
    o.log.borrow_mut().clear();
    o.flow
        .update(cx, |flow, cx| flow.request_launch(LaunchAction::Game, cx));
    cx.run_until_parked();
    o.sim.render(cx);
    let timeline = o.timeline();
    let platform = timeline
        .iter()
        .position(|call| call == "nags platform")
        .expect("the platform facts were re-read");
    let start = timeline
        .iter()
        .position(|call| call.starts_with("start "))
        .expect("the game started");
    assert!(platform < start, "{timeline:?}");
    assert_eq!(
        timeline[0], "nags platform",
        "before anything else of the launch: {timeline:?}"
    );
    assert_eq!(
        timeline.last().map(String::as_str),
        Some(format!("start {PROFILE} Game").as_str()),
        "{timeline:?}"
    );
    assert!(matches!(o.status(cx), LaunchStatus::Running { .. }));

    // The trainer launch re-reads them too, before its own gate check.
    o.log.borrow_mut().clear();
    o.launch(cx, LaunchAction::Trainer);
    let timeline = o.timeline();
    assert_eq!(timeline[0], "nags platform", "{timeline:?}");
    assert_eq!(
        timeline.last().map(String::as_str),
        Some(format!("start {PROFILE} Trainer").as_str()),
        "{timeline:?}"
    );
    assert_eq!(
        o.calls(),
        ["load", "platform", "platform"],
        "one re-read per launch, no probe"
    );

    // Without a board the launch runs as before and nothing is read.
    let bare = open(cx, false);
    bare.log.borrow_mut().clear();
    bare.launch(cx, LaunchAction::Game);
    let timeline = bare.timeline();
    assert!(
        !timeline.iter().any(|call| call.contains("platform")),
        "{timeline:?}"
    );
    assert_eq!(
        timeline.last().map(String::as_str),
        Some(format!("start {PROFILE} Game").as_str())
    );
}

#[gpui::test]
fn opening_the_launch_options_tab_rereads_the_platform_facts_once(cx: &mut TestAppContext) {
    let o = open(cx, true);
    assert_eq!(o.calls(), ["load"]);
    o.hero_tab(cx, Some(HeroTab::Overview));
    o.hero_tab(cx, Some(HeroTab::Trainer));
    assert_eq!(o.calls(), ["load"], "other tabs read nothing");

    o.hero_tab(cx, Some(HeroTab::LaunchOptions));
    assert_eq!(o.calls(), ["load", "platform"], "the tab opening");
    // Staying on the tab, as every later hero notification reports it again.
    for _ in 0..3 {
        o.hero_tab(cx, Some(HeroTab::LaunchOptions));
    }
    assert_eq!(o.calls(), ["load", "platform"], "staying reads nothing");

    // Hero Detail closed while on the tab, then opened on it again: one more.
    o.hero_tab(cx, None);
    assert_eq!(o.calls(), ["load", "platform"]);
    o.hero_tab(cx, Some(HeroTab::LaunchOptions));
    assert_eq!(o.calls(), ["load", "platform", "platform"]);

    // Away and back: exactly one each time.
    o.hero_tab(cx, Some(HeroTab::Profiles));
    o.hero_tab(cx, Some(HeroTab::LaunchOptions));
    assert_eq!(o.calls(), ["load", "platform", "platform", "platform"]);

    // Without a board there is no port at all: the tab change asks nothing.
    let bare = open(cx, false);
    bare.hero_tab(cx, Some(HeroTab::LaunchOptions));
    assert!(bare.calls().is_empty(), "no board, nothing to read");
}

#[gpui::test]
fn nothing_redraws_while_idle(cx: &mut TestAppContext) {
    let o = open(cx, true);
    o.hero_tab(cx, Some(HeroTab::LaunchOptions));
    let banners = [PLATFORM_STATUS_ID, GAMESCOPE_ID, UMU, DECK, GAME];
    let before: Vec<Bounds<Pixels>> = banners
        .iter()
        .map(|id| o.sim.find(cx, *id).bounds())
        .collect();
    let calls = o.calls();
    let timeline = o.timeline();
    for _ in 0..20 {
        o.sim.render(cx);
    }
    assert_eq!(o.calls(), calls, "no port call while idle");
    assert_eq!(o.timeline(), timeline, "no launch-runner call while idle");
    for (id, bounds) in banners.iter().zip(&before) {
        assert_eq!(&o.sim.find(cx, *id).bounds(), bounds, "{id} moved");
    }
}
