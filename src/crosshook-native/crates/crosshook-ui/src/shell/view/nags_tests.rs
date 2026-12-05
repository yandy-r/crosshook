//! The shell's nag board (YAN-904) on the real shell over the fixture stores (`#[gpui::test]`):
//! the Library's banners above the page card and their Tab order, Settings › General's reset
//! through the board, and the production host's first probe.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::{Duration, Instant};

use crosshook_view_model::nags::{NagId, NagInputs, PlatformLive};
use crosshook_view_model::settings::SettingsSection;
use crosshook_view_model::ServiceError;
use crosshook_widgets::focus::FocusId;
use crosshook_widgets::overlay::Politeness;
use gpui::{px, size, AppContext as _, Bounds, Entity, Pixels, TestAppContext, VisualTestContext};

use super::panels::INSTANCE_WARNING_DISMISS_ID;
use super::{Shell, ShellHost};
use crate::app::MIN_WINDOW;
use crate::bridge::{LocalFuture, NagsPort, Session};
use crate::screens::library::SEARCH_ID;
use crate::screens::nag_board::fake::{inputs, FakePort, Script};
use crate::screens::nag_board::NagBoardHost;
use crate::screens::settings::{RESET_TIPS_ID, RETRY_PROBE_ID};
use crate::shell::route::Route;
use crate::testing::{
    fixture_app, fixture_nag_board_host, fixture_session, fixture_shell_host, FixtureApp, Simulator,
};

/// Focus ids of the banners and controls the scripted inputs produce on the Library.
const UMU: &str = "nag.umu_run";
const UMU_COPY: &str = "nag.umu_run.copy";
const UMU_DISMISS: &str = "nag.umu_run.dismiss";
const DECK: &str = "nag.steam_deck_caveats";
const DECK_DISMISS: &str = "nag.steam_deck_caveats.dismiss";
/// The scripted tool nag, which the Library does not list.
const TOOL: &str = "nag.winetricks";
const TOGGLE_SIDEBAR: &str = "nav.toggle-sidebar";

/// The fixture app, kept alive as long as the shell: its `Drop` shuts the app down.
struct Fixture {
    /// Held, never read: dropping it would shut the app the shell still uses.
    _app: FixtureApp,
    sim: Simulator,
}

/// Opens the shell over the fixture stores at `viewport`, after `tune` adjusted the host
/// (its nag board above all).
fn open(
    cx: &mut TestAppContext,
    viewport: (f32, f32),
    tune: impl FnOnce(&mut ShellHost, &Session),
) -> (Entity<Shell>, &mut VisualTestContext, Fixture) {
    let app = fixture_app().expect("the fixture app");
    let session = fixture_session(&app);
    let mut host = fixture_shell_host(&session, None);
    tune(&mut host, &session);
    let (sim, view) = crate::testing::open_at(cx, viewport, |window, cx| {
        cx.new(|cx| Shell::new(host, window, cx))
    })
    .expect("the shell opens");
    let cx = VisualTestContext::from_window(sim.window(), cx).into_mut();
    cx.run_until_parked();
    (view, cx, Fixture { _app: app, sim })
}

/// A board on the scripted port, driven by hand (no app events).
fn scripted(script: Rc<RefCell<Script>>) -> NagBoardHost {
    NagBoardHost {
        port: Rc::new(FakePort(script)),
        events: None,
        links: None,
    }
}

/// The scripted port over a store the reset clears: once `reset` is recorded (and did not
/// fail), the next `load` answers without persisted dismissals, as the real service does
/// after `reset_nag_dismissals`.
struct ResettingPort {
    script: Rc<RefCell<Script>>,
    inner: FakePort,
}

impl NagsPort for ResettingPort {
    fn load(&self) -> LocalFuture<Result<NagInputs, ServiceError>> {
        self.inner.load()
    }

    fn platform(&self) -> LocalFuture<PlatformLive> {
        self.inner.platform()
    }

    fn dismiss(&self, id: NagId) -> LocalFuture<Result<(), ServiceError>> {
        self.inner.dismiss(id)
    }

    fn reset(&self) -> LocalFuture<Result<(), ServiceError>> {
        let answer = self.inner.reset();
        if !self.script.borrow().fail_writes {
            self.script.borrow_mut().inputs.persisted_dismissals.clear();
        }
        answer
    }
}

fn calls(script: &Rc<RefCell<Script>>) -> Vec<&'static str> {
    script.borrow().calls.clone()
}

fn focused(view: &Entity<Shell>, cx: &mut VisualTestContext) -> Option<FocusId> {
    view.read_with(cx, |shell, _| shell.focus().zones().focused().cloned())
}

/// Whether the focus layer takes `id`: a disabled control is drawn but never focused.
fn focusable(view: &Entity<Shell>, cx: &mut VisualTestContext, id: &'static str) -> bool {
    view.update_in(cx, |shell, window, cx| {
        shell.focus_control(&FocusId::from(id), window, cx)
    })
}

fn focus(view: &Entity<Shell>, cx: &mut VisualTestContext, id: &'static str) {
    assert!(focusable(view, cx, id), "could not focus {id}");
    cx.run_until_parked();
}

/// Focuses `id` the way a keyboard move does, scrolling it into view for a pointer click.
/// Motion is reduced first so the scroll lands at once: a tween never advances on the
/// headless frame loop (Settings › Appearance resolves `Auto` motion to "animate").
fn reveal(view: &Entity<Shell>, cx: &mut VisualTestContext, id: &'static str) {
    cx.update(|_, cx| cx.set_reduce_motion(true));
    let done = view.update_in(cx, |shell, window, cx| {
        shell.focus.mark_navigation_input();
        shell.focus.focus_and_reveal(&FocusId::from(id), window, cx)
    });
    assert!(done, "could not reveal {id}");
    cx.run_until_parked();
}

fn tab(cx: &mut VisualTestContext) {
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
}

fn resize(cx: &mut VisualTestContext, (w, h): (f32, f32)) {
    cx.simulate_resize(size(px(w), px(h)));
    cx.run_until_parked();
}

/// The top and bottom edges of `bounds`, in window pixels.
fn edges(bounds: Bounds<Pixels>) -> (f32, f32) {
    let top = f32::from(bounds.origin.y);
    (top, top + f32::from(bounds.size.height))
}

/// Opens Settings (on General) the way the other shell tests navigate.
fn open_general(view: &Entity<Shell>, cx: &mut VisualTestContext) {
    view.update_in(cx, |shell, window, cx| {
        shell.navigate(Route::Settings, window, cx);
    });
    cx.run_until_parked();
    let section = view.read_with(cx, |shell, cx| {
        shell
            .settings()
            .expect("Settings is hosted")
            .read(cx)
            .view_model()
            .section()
    });
    assert_eq!(section, SettingsSection::General);
}

/// The assertive live message, as the shell's toasts announce through it.
fn assertive(view: &Entity<Shell>, cx: &mut VisualTestContext) -> Option<String> {
    view.read_with(cx, |shell, cx| {
        shell
            .announcer
            .current(Politeness::Assertive, cx)
            .map(|message| message.text)
    })
}

/// Renders until the board's first probe answered. The real port runs the probe on the
/// fixture app's runtime, a thread of its own, so this is a test driver polling for it.
#[allow(clippy::disallowed_methods)] // test driver waits for the app runtime, never a UI thread
fn wait_for_first_probe(view: &Entity<Shell>, cx: &mut VisualTestContext, sim: &Simulator) {
    let board = view
        .read_with(cx, |shell, _| shell.nags().cloned())
        .expect("the production host builds the board");
    let deadline = Instant::now() + Duration::from_secs(10);
    while !board.read_with(cx, |board, _| board.registry().is_loaded()) {
        assert!(
            Instant::now() < deadline,
            "the production port never answered the first probe"
        );
        std::thread::sleep(Duration::from_millis(5));
        sim.render(cx);
    }
}

#[gpui::test]
fn library_shows_its_nags_above_the_page_and_tab_reaches_them_first(cx: &mut TestAppContext) {
    let script = Rc::new(RefCell::new(Script {
        inputs: inputs(),
        ..Script::default()
    }));
    let (view, cx, fixture) = open(cx, (1440.0, 900.0), |host, _| {
        host.nags = Some(scripted(script.clone()));
    });
    let sim = fixture.sim;
    assert_eq!(calls(&script), ["load"], "the board probes once on mount");

    // The umu banner, then the Steam Deck caveats, each above the next and above the
    // page's search box, at the desk size and at the smallest window.
    for size in [(1440.0, 900.0), (MIN_WINDOW.width, MIN_WINDOW.height)] {
        resize(cx, size);
        let umu = edges(sim.find(cx, UMU).bounds());
        let deck = edges(sim.find(cx, DECK).bounds());
        let search = edges(sim.find(cx, SEARCH_ID).bounds());
        assert!(
            umu.1 <= deck.0 && deck.1 <= search.0,
            "{size:?}: umu {umu:?}, Steam Deck {deck:?}, search {search:?}"
        );
    }
    assert!(
        sim.try_find(cx, TOOL).is_none(),
        "the Library lists no tool nag"
    );

    // Tab from the sidebar reaches the banners' controls, then the page.
    focus(&view, cx, TOGGLE_SIDEBAR);
    for id in [UMU_COPY, UMU_DISMISS, DECK_DISMISS, SEARCH_ID] {
        tab(cx);
        assert_eq!(
            focused(&view, cx),
            Some(FocusId::from(id)),
            "Tab order at {id}"
        );
    }

    // Enter on a focused Dismiss hides that banner in the same frame, and only that one.
    focus(&view, cx, UMU_DISMISS);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    for gone in [UMU, UMU_COPY, UMU_DISMISS] {
        assert!(sim.try_find(cx, gone).is_none(), "{gone} is still drawn");
    }
    assert!(sim.try_find(cx, DECK).is_some(), "the other banner stays");
    assert_eq!(script.borrow().dismissed, [NagId::UmuInstall]);
    assert_eq!(calls(&script), ["load", "dismiss"]);

    // With the unguarded-instance warning shown too, its Dismiss still comes first.
    let script = Rc::new(RefCell::new(Script {
        inputs: inputs(),
        ..Script::default()
    }));
    let (view, cx, _fixture) = open(cx, (MIN_WINDOW.width, MIN_WINDOW.height), |host, _| {
        host.nags = Some(scripted(script.clone()));
        host.instance_unguarded = true;
    });
    focus(&view, cx, TOGGLE_SIDEBAR);
    tab(cx);
    assert_eq!(
        focused(&view, cx),
        Some(FocusId::from(INSTANCE_WARNING_DISMISS_ID))
    );
    tab(cx);
    assert_eq!(focused(&view, cx), Some(FocusId::from(UMU_COPY)));

    // Without a board there is no nag element at all.
    let (view, cx, _fixture) = open(cx, (MIN_WINDOW.width, MIN_WINDOW.height), |_, _| {});
    assert!(view.read_with(cx, |shell, _| shell.nags().is_none()));
    let nags: Vec<String> = cx.update(|window, _| {
        gpui_base::test_support::snapshots(window)
            .into_iter()
            .filter_map(|widget| widget.path().last().map(ToString::to_string))
            .filter(|id| id.starts_with("nag."))
            .collect()
    });
    assert!(nags.is_empty(), "a shell without a board drew {nags:?}");
}

#[gpui::test]
fn settings_general_resets_dismissed_tips_through_the_board(cx: &mut TestAppContext) {
    let with_dismissal = || {
        Rc::new(RefCell::new(Script {
            inputs: NagInputs {
                persisted_dismissals: BTreeSet::from(["umu_run".to_owned()]),
                ..inputs()
            },
            ..Script::default()
        }))
    };
    let resetting = |script: Rc<RefCell<Script>>| NagBoardHost {
        port: Rc::new(ResettingPort {
            script: script.clone(),
            inner: FakePort(script),
        }),
        events: None,
        links: None,
    };
    let desk = (1440.0, 1000.0);

    // A persisted dismissal enables the button; the reset runs and the board re-probes.
    let script = with_dismissal();
    let (view, cx, fixture) = open(cx, desk, |host, _| {
        host.nags = Some(resetting(script.clone()));
    });
    let sim = fixture.sim;
    open_general(&view, cx);
    assert_eq!(
        sim.find(cx, RESET_TIPS_ID).label(),
        Some("Reset dismissed tips")
    );
    assert!(
        focusable(&view, cx, RESET_TIPS_ID),
        "enabled while a dismissal is persisted"
    );
    reveal(&view, cx, RESET_TIPS_ID);
    sim.click(cx, RESET_TIPS_ID);
    assert_eq!(
        calls(&script),
        ["load", "reset", "load"],
        "the reset runs, then the board re-probes"
    );
    assert!(
        sim.try_find(cx, RESET_TIPS_ID).is_some(),
        "the block stays once nothing is dismissed"
    );
    assert!(
        !focusable(&view, cx, RESET_TIPS_ID),
        "the button is disabled when nothing is dismissed any more"
    );
    assert_eq!(assertive(&view, cx), None, "a success is silent");

    // A failing write is toasted once, assertively, and keeps the button enabled.
    let script = with_dismissal();
    script.borrow_mut().fail_writes = true;
    let (view, cx, _fixture) = open(cx, desk, |host, _| {
        host.nags = Some(resetting(script.clone()));
    });
    open_general(&view, cx);
    focus(&view, cx, RESET_TIPS_ID);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    // The alert may wait for the announcer's gap after a status shown just before it.
    cx.executor()
        .advance_clock(crosshook_widgets::a11y::LiveConfig::default().region_gap);
    cx.run_until_parked();
    assert_eq!(
        calls(&script),
        ["load", "reset"],
        "a failed reset does not re-probe"
    );
    assert_eq!(
        assertive(&view, cx).as_deref(),
        Some("Tips not restored"),
        "the board toasts the failure"
    );
    assert!(
        focusable(&view, cx, RESET_TIPS_ID),
        "the dismissal is still there to restore, so the button stays enabled"
    );

    // Without a board the block is absent.
    let (view, cx, fixture) = open(cx, desk, |_, _| {});
    open_general(&view, cx);
    assert!(
        fixture.sim.try_find(cx, RESET_TIPS_ID).is_none(),
        "no board, no block"
    );
}

#[gpui::test]
fn settings_general_offers_check_again_when_the_probe_after_a_reset_fails(cx: &mut TestAppContext) {
    // The umu tip is dismissed and persisted: the service removed its guidance.
    let script = Rc::new(RefCell::new(Script {
        inputs: NagInputs {
            persisted_dismissals: BTreeSet::from(["umu_run".to_owned()]),
            ..inputs()
        },
        ..Script::default()
    }));
    script.borrow_mut().inputs.readiness.umu = None;
    let (view, cx, fixture) = open(cx, (1440.0, 1000.0), |host, _| {
        host.nags = Some(NagBoardHost {
            port: Rc::new(ResettingPort {
                script: script.clone(),
                inner: FakePort(script.clone()),
            }),
            events: None,
            links: None,
        });
    });
    let sim = fixture.sim;
    open_general(&view, cx);
    assert!(
        sim.try_find(cx, RETRY_PROBE_ID).is_none(),
        "nothing to retry yet"
    );

    // The reset succeeds and the probe after it fails: Check again is offered.
    script.borrow_mut().fail_load = true;
    reveal(&view, cx, RESET_TIPS_ID);
    sim.click(cx, RESET_TIPS_ID);
    assert_eq!(calls(&script), ["load", "reset", "load"]);
    assert_eq!(sim.find(cx, RETRY_PROBE_ID).label(), Some("Check again"));
    assert!(focusable(&view, cx, RETRY_PROBE_ID));

    // A retry that fails again keeps it; one that succeeds removes it.
    reveal(&view, cx, RETRY_PROBE_ID);
    sim.click(cx, RETRY_PROBE_ID);
    assert_eq!(calls(&script), ["load", "reset", "load", "load"]);
    assert!(sim.try_find(cx, RETRY_PROBE_ID).is_some());
    {
        let mut script = script.borrow_mut();
        script.fail_load = false;
        script.inputs.readiness.umu = inputs().readiness.umu;
    }
    reveal(&view, cx, RETRY_PROBE_ID);
    sim.click(cx, RETRY_PROBE_ID);
    assert_eq!(calls(&script), ["load", "reset", "load", "load", "load"]);
    assert!(
        sim.try_find(cx, RETRY_PROBE_ID).is_none(),
        "the probe succeeded"
    );
    let board = view
        .read_with(cx, |shell, _| shell.nags().cloned())
        .expect("the board");
    assert!(
        board.read_with(cx, |board, _| board.registry().load_error().is_none()),
        "the restored umu tip is back in the inputs"
    );
}

#[gpui::test]
fn the_production_host_probes_once_on_mount(cx: &mut TestAppContext) {
    let (view, cx, fixture) = open(
        cx,
        (MIN_WINDOW.width, MIN_WINDOW.height),
        |host, session| host.nags = Some(fixture_nag_board_host(session)),
    );
    wait_for_first_probe(&view, cx, &fixture.sim);
    let board = view
        .read_with(cx, |shell, _| shell.nags().cloned())
        .expect("the production host builds the board");
    for _ in 0..3 {
        fixture.sim.render(cx);
    }
    assert!(
        board.read_with(cx, |board, _| board.registry().is_loaded()),
        "the first probe's answer stays"
    );
}
