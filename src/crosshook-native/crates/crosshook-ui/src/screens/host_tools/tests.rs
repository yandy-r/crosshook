//! Host Tools page tests (`#[gpui::test]`): a scripted port behind the
//! bridge seam and a nag board over the scripted nag port, so no host probe
//! runs. Covers first paint from the cached snapshot, the skeleton without
//! one, the shared refresh probe, filters, details and copy.

use std::cell::RefCell;
use std::future::{pending, ready};
use std::rc::Rc;

use crosshook_view_model::host_tools::{CategoryFilter, HostToolsSnapshot, Intent, ToolDetails};
use crosshook_view_model::testing::host_tools::snapshot;
use crosshook_view_model::ServiceError;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::overlay::Overlays;
use gpui::{
    div, App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render,
    Styled as _, TestAppContext, Window,
};

use super::toolbar::{CLEAR_ID, SEARCH_ID};
use super::{build, HostToolsHost, HostToolsScreen, REFRESH_ID};
use crate::bridge::host_tools::HostToolsPort;
use crate::bridge::LocalFuture;
use crate::platform::clipboard::{Clipboard as _, MemoryClipboard};
use crate::platform::links::{ExternalLinks, LinkOpenError};
use crate::screens::nag_board::fake::{FakePort, Script, PROBE_FAILED};
use crate::screens::nag_board::{NagBoard, NagBoardHost};
use crate::testing::{self, Simulator};

#[derive(Default)]
pub(super) struct Backend {
    cached: Option<HostToolsSnapshot>,
    /// The snapshot read never answers (the skeleton state).
    hang: bool,
    calls: Vec<String>,
}

#[derive(Clone, Default)]
struct Fake(Rc<RefCell<Backend>>);

impl HostToolsPort for Fake {
    fn cached(&self) -> LocalFuture<Result<Option<HostToolsSnapshot>, ServiceError>> {
        let mut backend = self.0.borrow_mut();
        backend.calls.push("cached".to_owned());
        if backend.hang {
            return Box::pin(pending());
        }
        Box::pin(ready(Ok(backend.cached.clone())))
    }

    fn live(&self) -> LocalFuture<Result<HostToolsSnapshot, ServiceError>> {
        self.0.borrow_mut().calls.push("live".to_owned());
        Box::pin(ready(Ok(snapshot())))
    }

    fn details(&self, tool_id: String) -> LocalFuture<Result<ToolDetails, ServiceError>> {
        self.0.borrow_mut().calls.push(format!("details:{tool_id}"));
        Box::pin(ready(Ok(ToolDetails {
            version: Some("3.14.2".to_owned()),
            path: Some("/usr/bin/gamescope".to_owned()),
            copy_path: Some("/usr/bin/gamescope".to_owned()),
        })))
    }
}

#[derive(Default)]
struct Links(RefCell<Vec<String>>);

impl ExternalLinks for Links {
    fn open(&self, url: String, _: &mut App) -> LocalFuture<Result<(), LinkOpenError>> {
        self.0.borrow_mut().push(url);
        Box::pin(ready(Ok(())))
    }
}

struct Harness {
    overlays: Overlays,
    focus: FocusLayer,
    screen: Entity<HostToolsScreen>,
}

impl Render for Harness {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let page = build(&self.screen, &mut self.focus, window, cx);
        let layers = self.overlays.render(&mut self.focus, window, cx);
        let root = div().size_full().child(page).children(layers);
        let root = self.focus.install(root, |h: &mut Self| &mut h.focus, cx);
        self.overlays.install(root, cx)
    }
}

pub(super) struct Rig {
    pub(super) sim: Simulator,
    screen: Entity<HostToolsScreen>,
    backend: Rc<RefCell<Backend>>,
    nags: Rc<RefCell<Script>>,
    clipboard: Rc<MemoryClipboard>,
    links: Rc<Links>,
}

pub(super) fn rig(cx: &mut TestAppContext, backend: Backend, nags: Script) -> Rig {
    let backend = Rc::new(RefCell::new(backend));
    let nags = Rc::new(RefCell::new(nags));
    let clipboard = Rc::new(MemoryClipboard::default());
    let links = Rc::new(Links::default());
    let host = HostToolsHost {
        port: Rc::new(Fake(backend.clone())),
        clipboard: clipboard.clone(),
        links: links.clone(),
    };
    let script = nags.clone();
    let (sim, harness) = testing::open_at(cx, (1440., 4800.), move |window, cx| {
        cx.new(|cx| {
            let overlays = Overlays::new(cx);
            overlays.attach(window, cx, |h: &mut Harness| &mut h.focus);
            let board_host = NagBoardHost {
                port: Rc::new(FakePort(script)),
                events: None,
                links: None,
            };
            let board_overlays = overlays.clone();
            let board = cx.new(|cx| NagBoard::new(board_host, board_overlays, cx));
            let page_overlays = overlays.clone();
            let screen = cx.new(|cx| HostToolsScreen::new(host, board, page_overlays, window, cx));
            cx.observe(&screen, |_, _, cx| cx.notify()).detach();
            Harness {
                overlays,
                focus: FocusLayer::new("host-tools-test", cx),
                screen,
            }
        })
    })
    .expect("the test window opens");
    sim.render(cx);
    let screen = harness.read_with(cx, |h, _| h.screen.clone());
    Rig {
        sim,
        screen,
        backend,
        nags,
        clipboard,
        links,
    }
}

pub(super) fn cached() -> Backend {
    Backend {
        cached: Some(snapshot()),
        ..Backend::default()
    }
}

fn loads(rig: &Rig) -> usize {
    rig.nags
        .borrow()
        .calls
        .iter()
        .filter(|call| **call == "load")
        .count()
}

fn calls(rig: &Rig) -> Vec<String> {
    rig.backend.borrow().calls.clone()
}

#[gpui::test]
fn first_paint_uses_the_cached_snapshot_without_a_page_probe(cx: &mut TestAppContext) {
    let rig = rig(cx, cached(), Script::default());
    rig.screen.read_with(cx, |s, _| {
        assert_eq!(s.model().tools().len(), 8);
        assert!(!s.model().initial_loading());
    });
    // The board's own mount probe is the only one; the page only read the cache
    // (again after that probe answered).
    assert_eq!(loads(&rig), 1);
    assert!(calls(&rig).iter().all(|call| call == "cached"));
    assert_eq!(rig.sim.find(cx, REFRESH_ID).label(), Some("Refresh checks"));
    assert!(rig.sim.try_find(cx, "host-tools.tool.7.guidance").is_some());
}

#[gpui::test]
fn without_a_snapshot_the_page_shows_the_skeleton(cx: &mut TestAppContext) {
    let rig = rig(
        cx,
        Backend {
            hang: true,
            ..Backend::default()
        },
        Script::default(),
    );
    rig.screen.read_with(cx, |s, _| {
        assert!(s.model().initial_loading());
        assert!(s.model().snapshot().is_none());
    });
    assert!(rig.sim.try_find(cx, "host-tools.tool.0.guidance").is_none());
}

#[gpui::test]
fn nothing_persisted_falls_back_to_one_live_probe(cx: &mut TestAppContext) {
    let rig = rig(cx, Backend::default(), Script::default());
    assert_eq!(calls(&rig), ["cached", "cached", "live"]);
    assert_eq!(loads(&rig), 1);
    rig.screen
        .read_with(cx, |s, _| assert_eq!(s.model().tools().len(), 8));
}

#[gpui::test]
fn refresh_runs_the_shared_probe_then_rereads_the_snapshot(cx: &mut TestAppContext) {
    let rig = rig(cx, cached(), Script::default());
    let before = calls(&rig).len();
    rig.sim.click(cx, REFRESH_ID);
    assert_eq!(loads(&rig), 2);
    assert_eq!(calls(&rig).len(), before + 1);
    assert_eq!(calls(&rig).last().map(String::as_str), Some("cached"));

    rig.nags.borrow_mut().fail_load = true;
    rig.sim.click(cx, REFRESH_ID);
    assert_eq!(loads(&rig), 3);
    rig.screen.read_with(cx, |s, _| {
        assert_eq!(
            s.model().refresh_error().map(|e| e.message.as_str()),
            Some(PROBE_FAILED)
        );
        assert_eq!(s.model().tools().len(), 8);
    });
    assert_eq!(rig.sim.find(cx, "host-tools.retry").label(), Some("Retry"));
    rig.nags.borrow_mut().fail_load = false;
    rig.sim.click(cx, "host-tools.retry");
    assert!(rig.sim.try_find(cx, "host-tools.retry").is_none());
}

#[gpui::test]
fn search_and_category_filter_the_cards_and_clear_restores_them(cx: &mut TestAppContext) {
    let rig = rig(cx, cached(), Script::default());
    rig.sim.click(cx, SEARCH_ID);
    rig.sim.type_text(cx, "pacman");
    let ids: Vec<String> = rig.screen.read_with(cx, |s, _| {
        s.model()
            .filtered()
            .iter()
            .map(|t| t.tool_id.clone())
            .collect()
    });
    assert_eq!(ids, ["mangohud", "winetricks"]);
    assert!(rig.sim.try_find(cx, "host-tools.tool.1.guidance").is_some());
    assert!(rig.sim.try_find(cx, "host-tools.tool.0.guidance").is_none());

    rig.screen.update(cx, |s, cx| {
        s.send(Intent::SetCategory(CategoryFilter::Overlay), cx);
    });
    rig.sim.render(cx);
    assert!(rig.sim.try_find(cx, "host-tools.tool.3.guidance").is_none());
    rig.sim.click(cx, CLEAR_ID);
    rig.screen.read_with(cx, |s, _| {
        assert!(!s.model().filters().is_active());
        assert_eq!(s.model().filtered().len(), 8);
    });
}

#[gpui::test]
fn copy_places_the_exact_install_command_and_docs_open_through_the_link_seam(
    cx: &mut TestAppContext,
) {
    let rig = rig(cx, cached(), Script::default());
    rig.sim.click(cx, "host-tools.tool.1.guidance");
    assert_eq!(
        rig.sim.find(cx, "host-tools.tool.1.guidance").label(),
        Some("Hide guidance")
    );
    rig.sim.click(cx, "host-tools.tool.1.copy");
    assert_eq!(
        cx.read(|app| rig.clipboard.read_text(app)).as_deref(),
        Some("sudo pacman -S mangohud")
    );
    rig.sim.click(cx, "host-tools.tool.1.docs");
    assert_eq!(
        *rig.links.0.borrow(),
        ["https://github.com/flightlessmango/MangoHud"]
    );
    // A tool with alternatives only offers no Copy command.
    rig.sim.click(cx, "host-tools.tool.6.guidance");
    assert!(rig.sim.try_find(cx, "host-tools.tool.6.copy").is_none());
}

#[gpui::test]
fn details_probe_once_then_show_and_copy_the_path(cx: &mut TestAppContext) {
    let rig = rig(cx, cached(), Script::default());
    rig.sim.click(cx, "host-tools.tool.0.details");
    assert_eq!(
        calls(&rig).last().map(String::as_str),
        Some("details:gamescope")
    );
    assert_eq!(
        rig.sim.find(cx, "host-tools.tool.0.details").label(),
        Some("Hide details")
    );
    rig.sim.click(cx, "host-tools.tool.0.copy-path");
    assert_eq!(
        cx.read(|app| rig.clipboard.read_text(app)).as_deref(),
        Some("/usr/bin/gamescope")
    );
    // Close and reopen: the known details show without a second probe.
    rig.sim.click(cx, "host-tools.tool.0.details");
    rig.sim.click(cx, "host-tools.tool.0.details");
    let probes = calls(&rig)
        .iter()
        .filter(|c| c.starts_with("details:"))
        .count();
    assert_eq!(probes, 1);
    // Search now matches the probed version.
    rig.screen
        .update(cx, |s, cx| s.send(Intent::SetQuery("3.14".to_owned()), cx));
    rig.screen
        .read_with(cx, |s, _| assert_eq!(s.model().filtered().len(), 1));
}

#[gpui::test]
fn capability_tiles_copy_their_hint_and_open_their_docs(cx: &mut TestAppContext) {
    let rig = rig(cx, cached(), Script::default());
    // MangoHud (snapshot index 1) is unavailable with a hint and docs; the
    // available Gamescope tile (index 0) offers neither.
    rig.sim.click(cx, "host-tools.capability.1.copy");
    assert_eq!(
        cx.read(|app| rig.clipboard.read_text(app)).as_deref(),
        Some("sudo pacman -S mangohud")
    );
    rig.sim.click(cx, "host-tools.capability.4.docs");
    assert_eq!(
        *rig.links.0.borrow(),
        ["https://github.com/Open-Wine-Components/umu-launcher"]
    );
    assert!(rig
        .sim
        .try_find(cx, "host-tools.capability.0.copy")
        .is_none());
    assert!(rig
        .sim
        .try_find(cx, "host-tools.capability.0.docs")
        .is_none());
}

#[gpui::test]
fn the_page_shows_the_board_nags_and_a_card_dismisses_its_reminder(cx: &mut TestAppContext) {
    use crosshook_view_model::nags::NagId;

    let nags = Script {
        inputs: crate::screens::nag_board::fake::inputs(),
        ..Script::default()
    };
    let rig = rig(cx, cached(), nags);
    assert!(rig.sim.try_find(cx, "platform.status").is_some());
    assert!(rig.sim.try_find(cx, "nag.umu_run.dismiss").is_some());
    assert!(rig.sim.try_find(cx, "nag.winetricks.dismiss").is_some());

    // Winetricks (snapshot index 3) is missing with an install command.
    rig.sim.click(cx, "host-tools.tool.3.guidance");
    assert!(rig.sim.try_find(cx, "host-tools.tool.3.copy").is_some());
    rig.sim.click(cx, "host-tools.tool.3.dismiss");
    assert_eq!(
        rig.nags.borrow().dismissed,
        [NagId::Tool("winetricks".to_owned())]
    );
    // The command and the banner hide; the card, its docs and the button stay.
    assert!(rig.sim.try_find(cx, "host-tools.tool.3.copy").is_none());
    assert!(rig.sim.try_find(cx, "host-tools.tool.3.docs").is_some());
    assert!(rig.sim.try_find(cx, "nag.winetricks.dismiss").is_none());
    // An installed tool offers no Dismiss reminder.
    rig.sim.click(cx, "host-tools.tool.0.guidance");
    assert!(rig.sim.try_find(cx, "host-tools.tool.0.dismiss").is_none());
}

#[test]
fn the_page_scroller_reveals_its_own_controls_and_its_banners() {
    use super::scrolls_with_page;
    assert!(scrolls_with_page("host-tools.tool.0.guidance"));
    assert!(scrolls_with_page("nag.winetricks.dismiss"));
    assert!(scrolls_with_page(
        crate::widgets::platform_banner::PLATFORM_STATUS_ID
    ));
    assert!(!scrolls_with_page("nav.host-tools"));
}
