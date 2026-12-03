//! Open documentation tests (`#[gpui::test]`, YAN-2813): which banners
//! offer it, its place in the Tab order (Copy → Open documentation →
//! Dismiss), activation by pointer and by Enter (the shell's A button), and
//! the fixed error toast when the link backend refuses the link.

use std::cell::RefCell;
use std::rc::Rc;

use crosshook_view_model::nags::NagInputs;
use crosshook_widgets::overlay::Politeness;
use gpui::TestAppContext;

use crate::platform::links::{ExternalLinks, LinkOpenError};
use crate::screens::nag_board::fake::{inputs, Script, TOOL_DOCS};
use crate::widgets::harness::{self, FakeLinks, Page, PAGE_BUTTON_ID};

/// The umu nag's documentation link in the scripted probe answer.
const UMU_DOCS: &str = "https://example.test/docs";
/// The Steam Deck caveats' issue tracker in the scripted probe answer.
const DECK_TRACKER: &str = "https://github.com/ValveSoftware/gamescope/issues";

/// A scripted port answering `inputs`.
fn script_with(inputs: NagInputs) -> Rc<RefCell<Script>> {
    Rc::new(RefCell::new(Script {
        inputs,
        ..Script::default()
    }))
}

/// `links` as the board's link backend.
fn backend(links: &Rc<FakeLinks>) -> Option<Rc<dyn ExternalLinks>> {
    Some(links.clone())
}

#[gpui::test]
fn each_nag_with_a_link_offers_a_labelled_open_documentation_button(cx: &mut TestAppContext) {
    // The tool has a docs link but no install guidance (no command for the
    // host's distro): it still offers Open documentation.
    let links = FakeLinks::answering(Ok(()));
    let (sim, view, _board) = harness::open_with_links(
        cx,
        Page::HostTools,
        harness::scripted(script_with(inputs())),
        backend(&links),
    );

    for (id, name) in [
        ("nag.umu_run.docs", "Open umu-launcher documentation"),
        (
            "nag.steam_deck_caveats.docs",
            "Open the Steam Deck caveats issue tracker",
        ),
        ("nag.winetricks.docs", "Open Winetricks documentation"),
    ] {
        let docs = sim.find(cx, id);
        assert_eq!(docs.role(), Some(gpui::Role::Button), "{id}");
        assert_eq!(docs.label(), Some(name), "{id}");
        assert_ne!(docs.disabled(), Some(true), "{id} is enabled");
    }

    assert!(
        sim.try_find(cx, "nag.winetricks.copy").is_none(),
        "no command"
    );
    sim.click(cx, "nag.winetricks.docs");
    assert_eq!(links.opened(), [TOOL_DOCS], "the tool's own link");

    // The same banners on the Library.
    harness::show(&view, &sim, cx, Page::Library);
    assert!(sim.try_find(cx, "nag.umu_run.docs").is_some());
    assert!(sim.try_find(cx, "nag.steam_deck_caveats.docs").is_some());
    assert_eq!(links.opened(), [TOOL_DOCS], "showing opens nothing");
}

#[gpui::test]
fn no_link_or_no_backend_means_no_open_documentation_button(cx: &mut TestAppContext) {
    // No link backend (a shell built without one): no button anywhere.
    let (sim, _view, _board) = harness::open(
        cx,
        Page::HostTools,
        harness::scripted(script_with(inputs())),
    );
    for id in [
        "nag.umu_run.docs",
        "nag.steam_deck_caveats.docs",
        "nag.winetricks.docs",
    ] {
        assert!(sim.try_find(cx, id).is_none(), "{id} without a backend");
    }

    // A backend, but links the bridge dropped (not https): no button, the
    // rest of the banner unchanged.
    let mut probe = inputs();
    probe.readiness.tools[0].docs_url = None;
    if let Some(umu) = probe.readiness.umu.as_mut() {
        umu.docs_url = None;
    }
    if let Some(deck) = probe.readiness.deck_caveats.as_mut() {
        deck.docs_url = None;
    }
    let links = FakeLinks::answering(Ok(()));
    let (sim, _view, _board) = harness::open_with_links(
        cx,
        Page::HostTools,
        harness::scripted(script_with(probe)),
        backend(&links),
    );
    for id in [
        "nag.umu_run.docs",
        "nag.steam_deck_caveats.docs",
        "nag.winetricks.docs",
    ] {
        assert!(sim.try_find(cx, id).is_none(), "{id} without a link");
    }
    assert!(sim.try_find(cx, "nag.umu_run.copy").is_some());
    assert!(sim.try_find(cx, "nag.umu_run.dismiss").is_some());
}

#[gpui::test]
fn tab_reaches_copy_then_open_documentation_then_dismiss(cx: &mut TestAppContext) {
    // The shell sends the D-pad as the arrow keys and A as Enter, so this is
    // also the order a controller walks.
    let script = script_with(inputs());
    let links = FakeLinks::answering(Ok(()));
    let (sim, _view, _board) = harness::open_with_links(
        cx,
        Page::Library,
        harness::scripted(script.clone()),
        backend(&links),
    );

    for id in [
        "nag.umu_run.copy",
        "nag.umu_run.docs",
        "nag.umu_run.dismiss",
        "nag.steam_deck_caveats.docs",
        "nag.steam_deck_caveats.dismiss",
        PAGE_BUTTON_ID,
    ] {
        sim.tap_key(cx, "tab");
        harness::assert_focused(&sim, cx, id);
    }
    for id in [
        "nag.steam_deck_caveats.dismiss",
        "nag.steam_deck_caveats.docs",
        "nag.umu_run.dismiss",
        "nag.umu_run.docs",
    ] {
        sim.tap_key(cx, "shift-tab");
        harness::assert_focused(&sim, cx, id);
    }

    // Enter (the controller's A) on the focused button opens the link.
    sim.tap_key(cx, "enter");
    assert_eq!(links.opened(), [UMU_DOCS]);
    harness::assert_focused(&sim, cx, "nag.umu_run.docs");
    assert_eq!(harness::calls(&script), ["load"], "no port call");
}

#[gpui::test]
fn clicking_opens_the_kept_link_and_leaves_the_banner(cx: &mut TestAppContext) {
    let script = script_with(inputs());
    let links = FakeLinks::answering(Ok(()));
    let (sim, view, _board) = harness::open_with_links(
        cx,
        Page::Library,
        harness::scripted(script.clone()),
        backend(&links),
    );

    sim.click(cx, "nag.steam_deck_caveats.docs");
    sim.click(cx, "nag.umu_run.docs");
    assert_eq!(
        links.opened(),
        [DECK_TRACKER, UMU_DOCS],
        "the links as kept"
    );
    assert!(
        sim.try_find(cx, "nag.umu_run").is_some(),
        "opening is not dismissing"
    );
    assert!(sim.try_find(cx, "nag.steam_deck_caveats").is_some());
    assert!(
        harness::announced(&view, cx).is_empty(),
        "an opened link is silent"
    );
    assert_eq!(harness::calls(&script), ["load"], "no port call");
    assert!(script.borrow().dismissed.is_empty());
}

#[gpui::test]
fn a_refused_or_failed_link_raises_one_fixed_error_toast(cx: &mut TestAppContext) {
    for (answer, title) in [
        (LinkOpenError::NotAllowed, "This link cannot be opened"),
        (LinkOpenError::PortalUnavailable, "Cannot open links"),
        (LinkOpenError::Failed, "The link could not be opened"),
    ] {
        let links = FakeLinks::answering(Err(answer));
        let (sim, view, _board) = harness::open_with_links(
            cx,
            Page::Library,
            harness::scripted(script_with(inputs())),
            backend(&links),
        );
        sim.click(cx, "nag.umu_run.docs");
        sim.render(cx);
        let announced = harness::announced(&view, cx);
        assert_eq!(
            announced,
            [(title.to_owned(), Politeness::Assertive)],
            "{answer:?}: one error toast"
        );
        assert!(
            announced
                .iter()
                .all(|(text, _)| !text.contains("example.test")),
            "the toast never echoes the link"
        );
        assert!(
            sim.try_find(cx, "nag.umu_run").is_some(),
            "{answer:?}: the banner stays"
        );
    }
}
