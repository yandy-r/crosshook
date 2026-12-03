//! Nag board tests (`#[gpui::test]`): the registry on a scripted port, the
//! error toasts, and the app-event path through `nag_intent` + `send`.

use std::cell::RefCell;
use std::rc::Rc;

use crosshook_view_model::nags::{Nag, NagId, NagRegistry, PlatformLive, Surface};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::overlay::{Announcer, Overlays, Politeness};
use gpui::{
    div, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _,
    TestAppContext, Window,
};

use super::fake::{inputs, FakePort, Script};
use super::{NagBoard, NagBoardHost};
use crate::bridge::{nag_intent, NagsPort, UiEvent};
use crate::testing;

/// What the harness's live regions were told, in order.
#[derive(Clone, Default)]
struct Recording(Rc<RefCell<Vec<(String, Politeness)>>>);

impl Announcer for Recording {
    fn announce(&self, message: &str, politeness: Politeness, _: &mut gpui::App) {
        self.0.borrow_mut().push((message.to_owned(), politeness));
    }
}

/// The root view a page lives in: the overlays, rendered the way the shell
/// renders them, and the board it observes.
struct Harness {
    board: Entity<NagBoard>,
    focus: FocusLayer,
    overlays: Overlays,
    announced: Rc<RefCell<Vec<(String, Politeness)>>>,
}

impl Render for Harness {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let layers = self.overlays.render(&mut self.focus, window, cx);
        let root = div().size_full().children(layers);
        let root = self.focus.install(root, |h: &mut Self| &mut h.focus, cx);
        self.overlays.install(root, cx)
    }
}

fn open(
    cx: &mut TestAppContext,
    script: Rc<RefCell<Script>>,
) -> (testing::Simulator, Entity<Harness>, Entity<NagBoard>) {
    let port: Rc<dyn NagsPort> = Rc::new(FakePort(script));
    let (sim, view) = testing::open(cx, |window, cx| {
        let announced = Recording::default();
        let overlays = Overlays::new(cx).with_announcer(announced.clone(), cx);
        let board = cx.new(|cx| {
            NagBoard::new(
                NagBoardHost {
                    port,
                    events: None,
                    links: None,
                },
                overlays.clone(),
                cx,
            )
        });
        cx.new(|cx| {
            overlays.attach(window, cx, |h: &mut Harness| &mut h.focus);
            cx.observe(&board, |_, _, cx| cx.notify()).detach();
            Harness {
                board,
                focus: FocusLayer::new("nag-board", cx),
                overlays,
                announced: announced.0,
            }
        })
    })
    .expect("open the harness");
    let board = view.read_with(cx, |h, _| h.board.clone());
    (sim, view, board)
}

/// The ids of the nags `surface` lists, in show order.
fn ids_of(registry: &NagRegistry, surface: Surface) -> Vec<NagId> {
    registry
        .nags_for(surface, None)
        .iter()
        .map(Nag::id)
        .collect()
}

fn ids(board: &Entity<NagBoard>, cx: &mut TestAppContext, surface: Surface) -> Vec<NagId> {
    board.read_with(cx, |board, _| ids_of(board.registry(), surface))
}

fn calls(script: &Rc<RefCell<Script>>) -> Vec<&'static str> {
    script.borrow().calls.clone()
}

fn announced(view: &Entity<Harness>, cx: &mut TestAppContext) -> Vec<(String, Politeness)> {
    view.read_with(cx, |h, _| h.announced.borrow().clone())
}

/// What the subscription does with an app event: maps it, and sends the
/// intent when there is one.
fn on_app_event(board: &Entity<NagBoard>, cx: &mut TestAppContext, event: &UiEvent) {
    board.update(cx, |board, cx| {
        if let Some(intent) = nag_intent(event) {
            board.send(intent, cx);
        }
    });
}

/// Whether `surface` lists the nag `id`.
fn shows(board: &Entity<NagBoard>, cx: &mut TestAppContext, surface: Surface, id: NagId) -> bool {
    ids(board, cx, surface).contains(&id)
}

#[gpui::test]
fn dismiss_hides_at_once_and_a_failed_write_raises_an_error_toast(cx: &mut TestAppContext) {
    let script = Rc::new(RefCell::new(Script {
        fail_writes: true,
        inputs: inputs(),
        ..Script::default()
    }));
    let (sim, view, board) = open(cx, script.clone());
    assert_eq!(calls(&script), ["load"], "the mount probes once");
    // The Library shows the umu nag and the Steam Deck caveats.
    assert_eq!(
        ids(&board, cx, Surface::Library),
        [NagId::UmuInstall, NagId::SteamDeckCaveats]
    );

    // The click hides the nag before the write answers: the next frame
    // already shows it gone, and the other nag stays.
    let remaining = board.update(cx, |board, cx| {
        board.dismiss(NagId::UmuInstall, cx);
        ids_of(board.registry(), Surface::Library)
    });
    assert_eq!(
        remaining,
        [NagId::SteamDeckCaveats],
        "hidden in the same update"
    );

    // The failed write brings it back and raises one error toast.
    sim.render(cx);
    assert!(
        shows(&board, cx, Surface::Library, NagId::UmuInstall),
        "the nag is shown again"
    );
    assert!(
        board.read_with(cx, |b, _| b.registry().dismiss_error().is_none()),
        "the error was reported once, then dropped"
    );
    assert!(!board.read_with(cx, |b, _| b.registry().can_reset()));
    assert_eq!(
        announced(&view, cx),
        [("Tip not dismissed".to_owned(), Politeness::Assertive)],
        "one error toast, nothing else"
    );
    assert_eq!(script.borrow().dismissed, [NagId::UmuInstall]);
}

#[gpui::test]
fn a_successful_dismissal_hides_the_nag_and_enables_reset(cx: &mut TestAppContext) {
    let script = Rc::new(RefCell::new(Script {
        inputs: inputs(),
        ..Script::default()
    }));
    let (sim, view, board) = open(cx, script.clone());
    assert!(!board.read_with(cx, |b, _| b.registry().can_reset()));

    board.update(cx, |b, cx| b.dismiss(NagId::UmuInstall, cx));
    sim.render(cx);
    board.read_with(cx, |board, _| {
        let registry = board.registry();
        assert_eq!(
            ids_of(registry, Surface::Library),
            [NagId::SteamDeckCaveats],
            "stays dismissed; the other nags are untouched"
        );
        assert!(registry.can_reset(), "the dismissal can be restored");
        assert!(registry.dismiss_error().is_none());
    });
    assert!(announced(&view, cx).is_empty(), "a success is silent");
    assert_eq!(calls(&script), ["load", "dismiss"]);
}

#[gpui::test]
fn app_events_drive_reload_and_platform_refresh(cx: &mut TestAppContext) {
    let script = Rc::new(RefCell::new(Script {
        live: PlatformLive {
            gamescope: true,
            ..PlatformLive::default()
        },
        inputs: inputs(),
        ..Script::default()
    }));
    let (sim, _view, board) = open(cx, script.clone());
    assert_eq!(calls(&script), ["load"]);
    assert!(!board.read_with(cx, |b, _| b.registry().gamescope_banner()));

    // Only the events `nag_intent` maps reach the registry.
    on_app_event(&board, cx, &UiEvent::GameArtChanged);
    on_app_event(
        &board,
        cx,
        &UiEvent::StartupJobFinished(crate::bridge::StartupJob::Health),
    );
    sim.render(cx);
    assert_eq!(calls(&script), ["load"], "unrelated events change nothing");

    on_app_event(&board, cx, &UiEvent::Resync);
    sim.render(cx);
    on_app_event(&board, cx, &UiEvent::BackgroundProtectionChanged);
    sim.render(cx);
    assert_eq!(
        calls(&script),
        ["load", "load", "platform"],
        "a resync re-probes, then the protection change refreshes the live facts"
    );
    assert!(
        board.read_with(cx, |b, _| b.registry().gamescope_banner()),
        "the live gamescope flag applied"
    );

    // The startup portal job refreshes the live facts too.
    on_app_event(
        &board,
        cx,
        &UiEvent::StartupJobFinished(crate::bridge::StartupJob::BackgroundPortal),
    );
    sim.render(cx);
    // A second banner is not raised: nothing changed in the registry.
    assert_eq!(calls(&script), ["load", "load", "platform", "platform"]);
}
