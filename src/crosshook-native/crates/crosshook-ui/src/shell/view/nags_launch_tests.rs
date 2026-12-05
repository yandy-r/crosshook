//! The launch area's banners in the production shell (YAN-904) over the fixture stores
//! (`#[gpui::test]`): Hero Detail's Launch options tab draws the platform status, the
//! nested-gamescope notice and the launch nags above the launch buttons, Tab reaches their
//! controls before Launch Game, Enter dismisses the notice for the session, and opening the
//! tab re-reads the platform facts exactly once.

use std::cell::RefCell;
use std::future::ready;
use std::rc::Rc;
use std::time::{Duration, Instant};

use crosshook_view_model::hero::HeroTab;
use crosshook_view_model::launch::{
    DependencyState, DependencyStatus, GateScope, LaunchAction, LaunchContext, LaunchMethod,
    PipelineProfile, RepairStatus, ValidationOutcome,
};
use crosshook_view_model::library::{LibraryIntent, LoadState, RunningSession, SessionId};
use crosshook_view_model::nags::PlatformLive;
use crosshook_view_model::ServiceError;
use crosshook_widgets::focus::FocusId;
use futures_util::StreamExt as _;
use gpui::{px, size, AppContext as _, Entity, Role, TestAppContext, VisualTestContext};

use super::{Shell, ShellHost, ShellLaunchHost};
use crate::bridge::{
    DepGatePort, InstallFeed, LaunchPort, LaunchTarget, LocalFuture, SessionFeed, SessionUpdate,
    StartedLaunch,
};
use crate::platform::clipboard::MemoryClipboard;
use crate::screens::launch::flow::LaunchHost;
use crate::screens::nag_board::fake::{inputs, FakePort, Script};
use crate::screens::nag_board::NagBoardHost;
use crate::testing::{fixture_app, fixture_session, fixture_shell_host, FixtureApp, Simulator};

/// The fixture profile whose launch method is `proton_run`, so the umu nag applies to it.
const PROFILE: &str = "bench-game-0000";
/// The Steam Deck's viewport (the core-loop harness's).
const VIEWPORT: (f32, f32) = (1280.0, 800.0);
const OVERVIEW_TAB: &str = "hero.tab.0";
const LAUNCH_TAB: &str = "hero.tab.2";
const PLATFORM_STATUS: &str = "platform.status";
const GAMESCOPE: &str = "platform.gamescope";
const GAMESCOPE_DISMISS: &str = "platform.gamescope.dismiss";
const UMU: &str = "nag.umu_run";
const UMU_COPY: &str = "nag.umu_run.copy";
const UMU_DISMISS: &str = "nag.umu_run.dismiss";
const DECK: &str = "nag.steam_deck_caveats";
const DECK_DISMISS: &str = "nag.steam_deck_caveats.dismiss";
const LAUNCH_GAME: &str = "launch.game";

/// A `proton_run` launch target with everything set, so Launch Game is enabled.
fn target(name: &str) -> LaunchTarget {
    LaunchTarget {
        context: LaunchContext::new(name, LaunchMethod::ProtonRun, true),
        pipeline: PipelineProfile {
            game_executable_path: "/games/bench/game.exe".into(),
            prefix_path: "/pfx/bench".into(),
            proton_path: "/proton".into(),
            steam_app_id: String::new(),
            trainer_path: "/trainers/bench/trainer.exe".into(),
            enabled_optimizations: 0,
        },
        gate: GateScope {
            profile_name: name.into(),
            prefix_path: "/pfx/bench".into(),
            required_packages: vec!["vcrun2019".into()],
            auto_install: false,
        },
    }
}

/// A launch runner that answers at once. Nothing is launched here: the test reads the launch
/// section and dismisses the gamescope notice.
struct FakeLaunch;

impl LaunchPort for FakeLaunch {
    fn load_target(&self, name: String) -> LocalFuture<Result<LaunchTarget, ServiceError>> {
        Box::pin(ready(Ok(target(&name))))
    }
    fn offline_readiness(&self, _: String) -> LocalFuture<Result<Vec<String>, ServiceError>> {
        Box::pin(ready(Ok(Vec::new())))
    }
    fn validate(&self, _: String, _: LaunchAction) -> LocalFuture<ValidationOutcome> {
        Box::pin(ready(ValidationOutcome::Passed))
    }
    fn start(&self, _: String, _: LaunchAction) -> LocalFuture<Result<StartedLaunch, String>> {
        let feed = SessionFeed::new(futures_util::stream::pending::<SessionUpdate>().boxed_local());
        Box::pin(ready(Ok(StartedLaunch {
            session: SessionId::new("session-1"),
            feed,
            warnings: Vec::new(),
        })))
    }
    fn preview(&self, _: String) -> LocalFuture<Result<crate::bridge::DryRun, ServiceError>> {
        Box::pin(ready(Err(ServiceError::new(
            crosshook_view_model::ServiceErrorKind::Internal,
            "no dry-run on the scripted runner",
        ))))
    }
    fn reset_sessions(&self, _: String) -> LocalFuture<Result<usize, ServiceError>> {
        Box::pin(ready(Ok(0)))
    }
    fn running_sessions(&self) -> LocalFuture<Result<(Vec<RunningSession>, u64), ServiceError>> {
        Box::pin(ready(Ok((Vec::new(), 0))))
    }
}

impl DepGatePort for FakeLaunch {
    fn repair_status(
        &self,
        _profile: String,
        _prefix: String,
    ) -> LocalFuture<Result<RepairStatus, ServiceError>> {
        Box::pin(ready(Ok(RepairStatus::default())))
    }
    fn dependency_status(
        &self,
        _: String,
        _: String,
    ) -> LocalFuture<Result<Vec<DependencyStatus>, ServiceError>> {
        Box::pin(ready(Ok(vec![DependencyStatus {
            package_name: "vcrun2019".into(),
            state: DependencyState::Installed,
        }])))
    }
    fn start_install(
        &self,
        _: String,
        _: String,
        _: Vec<String>,
    ) -> LocalFuture<Result<InstallFeed, ServiceError>> {
        Box::pin(ready(Err(ServiceError::new(
            crosshook_view_model::ServiceErrorKind::Unavailable,
            "offline mode is enabled",
        ))))
    }
    fn repair(
        &self,
        _profile: String,
        _prefix: String,
    ) -> LocalFuture<Result<RepairStatus, ServiceError>> {
        Box::pin(ready(Ok(RepairStatus::default())))
    }
}

/// The fixture app, kept alive as long as the shell: its `Drop` shuts the app down.
struct Fixture {
    /// Held, never read: dropping it would shut the app the shell still uses.
    _app: FixtureApp,
    sim: Simulator,
}

/// Opens the shell over the fixture stores with a launch host, the board on the scripted
/// port (driven by hand, no app events) and the real Library and Hero Detail hosts.
fn open(
    cx: &mut TestAppContext,
    script: Rc<RefCell<Script>>,
) -> (Entity<Shell>, &mut VisualTestContext, Fixture) {
    // The Library and Hero loads answer on the fixture runtime's own thread, which wakes
    // foreground tasks from there (the core-loop harness does the same).
    cx.executor().allow_parking();
    let app = fixture_app().expect("the fixture app");
    let session = fixture_session(&app);
    let clipboard = Rc::new(MemoryClipboard::default());
    let mut host: ShellHost = fixture_shell_host(
        &session,
        Some(ShellLaunchHost {
            flow: LaunchHost {
                launch: Rc::new(FakeLaunch),
                gate: Rc::new(FakeLaunch),
                prefix_deps: None,
                events: Rc::new(|_| gpui::Task::ready(())),
                clipboard: clipboard.clone(),
            },
            console_collapsed: true,
            persist_console: Rc::new(|_, _| {}),
            clipboard,
        }),
    );
    host.nags = Some(NagBoardHost {
        port: Rc::new(FakePort(script)),
        events: None,
        links: None,
    });
    let (sim, view) = crate::testing::open_at(cx, VIEWPORT, |window, cx| {
        cx.new(|cx| Shell::new(host, window, cx))
    })
    .expect("the shell opens");
    let cx = VisualTestContext::from_window(sim.window(), cx).into_mut();
    cx.run_until_parked();
    (view, cx, Fixture { _app: app, sim })
}

fn calls(script: &Rc<RefCell<Script>>) -> Vec<&'static str> {
    script.borrow().calls.clone()
}

fn focused(view: &Entity<Shell>, cx: &mut VisualTestContext) -> Option<FocusId> {
    view.read_with(cx, |shell, _| shell.focus().zones().focused().cloned())
}

fn focus(view: &Entity<Shell>, cx: &mut VisualTestContext, id: impl Into<FocusId>) {
    let id = id.into();
    let done = view.update_in(cx, |shell, window, cx| shell.focus_control(&id, window, cx));
    assert!(done, "could not focus {}", id.as_str());
    cx.run_until_parked();
}

fn tab(cx: &mut VisualTestContext) {
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
}

/// Renders until `done` holds. The Library and Hero loads answer on the fixture app's
/// runtime, a thread of its own, so this is a test driver polling for them.
#[allow(clippy::disallowed_methods)] // test driver waits for the app runtime, never a UI thread
fn settle(
    view: &Entity<Shell>,
    cx: &mut VisualTestContext,
    sim: &Simulator,
    done: impl Fn(&Shell, &gpui::App) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !view.read_with(cx, |shell, cx| done(shell, cx)) {
        assert!(Instant::now() < deadline, "the shell did not settle");
        std::thread::sleep(Duration::from_millis(5));
        sim.render(cx);
    }
}

/// Whether the launch flow has the profile's target, so Launch Game is enabled.
fn launch_ready(shell: &Shell, cx: &gpui::App) -> bool {
    shell
        .launch_flow()
        .is_some_and(|flow| flow.read(cx).can_launch_game(cx))
}

/// Opens Hero Detail for `name` on its Overview tab, the way Enter on the focused grid does,
/// and waits for the loads the launch section needs.
fn open_hero(view: &Entity<Shell>, cx: &mut VisualTestContext, sim: &Simulator, name: &str) {
    let library = view.read_with(cx, |shell, _| {
        shell
            .library()
            .expect("the fixture shell has a Library")
            .clone()
    });
    // The grid is focused the way a keyboard move does (at the Deck viewport the banners
    // above it can leave it no visible area to click); then the selection.
    let grid = library.read_with(cx, |screen, _| screen.items_focus_id());
    focus(view, cx, grid);
    library.update(cx, |screen, cx| {
        screen.send(LibraryIntent::Select(Some(name.to_owned())), cx);
    });
    sim.render(cx);
    sim.tap_key(cx, "enter");
    settle(view, cx, sim, |shell, cx| {
        shell.hero().is_some_and(|hero| {
            hero.read(cx).view_model().game() == Some(name) && launch_ready(shell, cx)
        })
    });
}

#[gpui::test]
fn tab_reaches_the_banner_controls_before_launch_game(cx: &mut TestAppContext) {
    let script = Rc::new(RefCell::new(Script {
        // Inside a gamescope session now; the first probe did not see it.
        live: PlatformLive {
            gamescope: true,
            ..PlatformLive::default()
        },
        inputs: inputs(),
        ..Script::default()
    }));
    let (view, cx, fixture) = open(cx, script.clone());
    let sim = fixture.sim;
    assert_eq!(calls(&script), ["load"], "the board probes once on mount");

    // The Library shows its nags above the grid; the shell handed the board to the flow.
    settle(&view, cx, &sim, |shell, cx| {
        shell
            .library()
            .is_some_and(|library| library.read(cx).view_model().load_state() == LoadState::Loaded)
    });
    assert_eq!(sim.find(cx, UMU).role(), Some(Role::Status));
    let flow = view.read_with(cx, |shell, _| {
        shell.launch_flow().cloned().expect("the launch flow")
    });
    assert!(
        flow.read_with(cx, |flow, _| flow.nags().is_some()),
        "the shell handed its board to the flow"
    );

    // Hero Detail on Overview: the Library's banners left with the grid, and the tab
    // shows no banner of its own.
    open_hero(&view, cx, &sim, PROFILE);
    assert_eq!(
        flow.read_with(cx, |flow, cx| flow.panel().read(cx).inputs().method),
        LaunchMethod::ProtonRun,
        "the fixture profile resolves to proton_run"
    );
    for id in [PLATFORM_STATUS, GAMESCOPE, UMU, DECK] {
        assert!(sim.try_find(cx, id).is_none(), "{id} on the Overview tab");
    }
    assert_eq!(
        calls(&script),
        ["load"],
        "opening Hero Detail reads nothing"
    );

    // The Launch options tab opens: the platform facts are re-read once, the status strip,
    // the gamescope notice and the nags rise above the launch buttons.
    sim.click(cx, LAUNCH_TAB);
    assert_eq!(
        calls(&script),
        ["load", "platform"],
        "opening the tab re-reads the platform facts once"
    );
    assert_eq!(
        hero_tab(&view, cx),
        Some(HeroTab::LaunchOptions),
        "the tab strip selected Launch options"
    );
    assert_eq!(sim.find(cx, PLATFORM_STATUS).role(), Some(Role::Status));
    assert_eq!(sim.find(cx, GAMESCOPE).role(), Some(Role::Alert));
    assert_eq!(
        sim.find(cx, UMU).role(),
        Some(Role::Status),
        "the umu nag for the proton_run fixture profile"
    );
    assert_eq!(sim.find(cx, DECK).role(), Some(Role::Status));
    let status = sim.find(cx, PLATFORM_STATUS).bounds();
    let notice = sim.find(cx, GAMESCOPE).bounds();
    let game = sim.find(cx, LAUNCH_GAME).bounds();
    assert!(
        f32::from(status.origin.y) < f32::from(notice.origin.y)
            && f32::from(notice.origin.y) < f32::from(game.origin.y),
        "the status strip {status:?}, the notice {notice:?}, Launch Game {game:?}"
    );

    // Tab from the strip's selected tab reaches the banner controls, then Launch Game.
    focus(&view, cx, LAUNCH_TAB);
    for id in [
        GAMESCOPE_DISMISS,
        UMU_COPY,
        UMU_DISMISS,
        DECK_DISMISS,
        LAUNCH_GAME,
    ] {
        tab(cx);
        assert_eq!(
            focused(&view, cx),
            Some(FocusId::from(id)),
            "Tab order at {id}"
        );
    }

    // Enter on the focused Dismiss hides the notice in the frame after the key, and the
    // session-only dismissal writes nothing.
    focus(&view, cx, GAMESCOPE_DISMISS);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(
        sim.try_find(cx, GAMESCOPE).is_none(),
        "hidden in the frame after the key"
    );
    assert!(
        sim.try_find(cx, PLATFORM_STATUS).is_some(),
        "the status strip stays"
    );
    assert_eq!(
        calls(&script),
        ["load", "platform"],
        "session-only: no write, no re-read"
    );

    // Staying on the tab across renders, a resize and the hero's own notifications reads
    // nothing: only the tab changing does.
    for _ in 0..5 {
        sim.render(cx);
    }
    let hero = view.read_with(cx, |shell, _| shell.hero().cloned().expect("the hero"));
    hero.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    cx.simulate_resize(size(px(1440.0), px(900.0)));
    cx.run_until_parked();
    sim.render(cx);
    assert_eq!(
        calls(&script),
        ["load", "platform"],
        "staying on the tab reads nothing"
    );
    assert_eq!(sim.find(cx, PLATFORM_STATUS).role(), Some(Role::Status));

    // Another tab reads nothing; coming back to Launch options triggers exactly one re-read,
    // and the session-only dismissal survives it. The Tab walk above scrolled the page to
    // Launch Game, so scroll back up to the tab strip first, as a pointer user would.
    hero.read_with(cx, |hero, _| {
        hero.scroll_handle()
            .set_offset(gpui::point(px(0.0), px(0.0)));
    });
    sim.render(cx);
    sim.click(cx, OVERVIEW_TAB);
    assert_eq!(
        calls(&script),
        ["load", "platform"],
        "another tab reads nothing"
    );
    sim.click(cx, LAUNCH_TAB);
    assert_eq!(
        calls(&script),
        ["load", "platform", "platform"],
        "coming back re-reads exactly once"
    );
    assert!(
        sim.try_find(cx, GAMESCOPE).is_none(),
        "the notice stays dismissed for the session"
    );
    assert_eq!(sim.find(cx, PLATFORM_STATUS).role(), Some(Role::Status));
    assert_eq!(
        sim.find(cx, "platform.status.gamescope").label(),
        Some("Inside gamescope"),
        "the strip lists the fact"
    );
}

/// The Hero Detail tab shown now.
fn hero_tab(view: &Entity<Shell>, cx: &mut VisualTestContext) -> Option<HeroTab> {
    view.read_with(cx, |shell, cx| {
        shell
            .hero()
            .and_then(|hero| hero.read(cx).view_model().tab())
    })
}
