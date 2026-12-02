//! Platform banner tests (`#[gpui::test]`): the facts of the status strip,
//! the shared background indicator and the session-only gamescope notice,
//! over the shared test host.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::TestAppContext;

use crate::screens::nag_board::fake::{inputs, Script};
use crate::screens::nag_board::NagBoard;
use crate::widgets::harness::{self, Page, ProbingPort};
use crate::widgets::platform_banner::{
    GAMESCOPE_DISMISS_ID, GAMESCOPE_ID, GAMESCOPE_TEXT, PLATFORM_BACKGROUND_ID,
    PLATFORM_CHECKED_ID, PLATFORM_DECK_ID, PLATFORM_GAMESCOPE_ID, PLATFORM_INSTALL_ID,
    PLATFORM_STATUS_ID, PLATFORM_STEAM_ID, PLATFORM_UMU_ID, PLATFORM_UNSHARE_ID,
};

#[gpui::test]
fn platform_status_lists_the_facts_and_reuses_the_background_indicator(cx: &mut TestAppContext) {
    // Before the first probe answered there is no strip and no notice.
    {
        let (sim, _view, _board) = harness::open(cx, Page::Platform, Rc::new(ProbingPort));
        assert!(sim.try_find(cx, PLATFORM_STATUS_ID).is_none());
        assert!(sim.try_find(cx, GAMESCOPE_ID).is_none());
    }

    // The fixture inputs are not Flatpak and find the Steam client but not
    // umu-run; the host is neither a Steam Deck nor inside gamescope.
    let mut probe = inputs();
    probe.platform.flatpak = false;
    let script = Rc::new(RefCell::new(Script {
        inputs: probe,
        ..Script::default()
    }));
    let (sim, _view, board) = harness::open(cx, Page::Platform, harness::scripted(script.clone()));

    let strip = sim.find(cx, PLATFORM_STATUS_ID);
    assert_eq!(strip.role(), Some(gpui::Role::Status));
    assert_eq!(strip.label(), Some("Platform status"));
    for (id, label) in [
        (PLATFORM_INSTALL_ID, "Native install"),
        (PLATFORM_STEAM_ID, "Steam client: found"),
        (PLATFORM_UMU_ID, "umu-run: missing"),
        (PLATFORM_UNSHARE_ID, "unshare --net: unavailable"),
        (PLATFORM_CHECKED_ID, "Checked 2026-12-02 10:00"),
    ] {
        let fact = sim.find(cx, id);
        assert_eq!(fact.role(), Some(gpui::Role::Status), "{id}");
        assert_eq!(fact.label(), Some(label), "{id}");
    }
    assert!(
        sim.try_find(cx, PLATFORM_DECK_ID).is_none(),
        "not a Steam Deck"
    );
    assert!(
        sim.try_find(cx, PLATFORM_GAMESCOPE_ID).is_none(),
        "not inside gamescope"
    );
    // The background fact is the Settings indicator, reused.
    let background = sim.find(cx, PLATFORM_BACKGROUND_ID);
    assert_eq!(background.role(), Some(gpui::Role::Status));
    assert!(
        background
            .label()
            .is_some_and(|label| label.starts_with("Background protection: ")),
        "{:?}",
        background.label()
    );
    assert!(
        sim.try_find(cx, GAMESCOPE_ID).is_none(),
        "no notice while the live flag is false"
    );

    // The live gamescope flag raises the notice, an alert, beside the strip.
    script.borrow_mut().live.gamescope = true;
    board.update(cx, NagBoard::refresh_platform);
    sim.render(cx);
    assert_eq!(harness::calls(&script), ["load", "platform"]);
    let notice = sim.find(cx, GAMESCOPE_ID);
    assert_eq!(notice.role(), Some(gpui::Role::Alert));
    assert_eq!(notice.label(), Some(GAMESCOPE_TEXT));
    let dismiss = sim.find(cx, GAMESCOPE_DISMISS_ID);
    assert_eq!(dismiss.role(), Some(gpui::Role::Button));
    assert_eq!(dismiss.label(), Some("Dismiss gamescope notice"));
    assert_eq!(
        sim.find(cx, PLATFORM_GAMESCOPE_ID).label(),
        Some("Inside gamescope"),
        "the strip lists the fact too"
    );

    // Dismissing is session-only: no port call, and it stays hidden.
    sim.click(cx, GAMESCOPE_DISMISS_ID);
    assert!(sim.try_find(cx, GAMESCOPE_ID).is_none());
    sim.render(cx);
    assert!(sim.try_find(cx, GAMESCOPE_ID).is_none(), "stays hidden");
    assert_eq!(
        harness::calls(&script),
        ["load", "platform"],
        "the click made no port call"
    );
    assert!(script.borrow().dismissed.is_empty());
    assert!(
        sim.try_find(cx, PLATFORM_STATUS_ID).is_some(),
        "the status strip stays"
    );
}

/// The flatpak, Steam Deck and available tones: each fact in turn, through a
/// probe answer that sets it.
#[gpui::test]
fn platform_status_tones_each_fact_from_the_probe_answer(cx: &mut TestAppContext) {
    let mut probe = inputs();
    probe.platform.flatpak = true;
    probe.platform.steam_deck = true;
    probe.platform.gamescope = true;
    probe.platform.unshare_net = true;
    probe.readiness.steam_client = false;
    probe.readiness.umu_available = true;
    probe.readiness.checked_at = None;
    let script = Rc::new(RefCell::new(Script {
        inputs: probe,
        ..Script::default()
    }));
    let (sim, _view, _board) = harness::open(cx, Page::Platform, harness::scripted(script.clone()));
    for (id, label) in [
        (PLATFORM_INSTALL_ID, "Flatpak"),
        (PLATFORM_STEAM_ID, "Steam client: missing"),
        (PLATFORM_UMU_ID, "umu-run: available"),
        (PLATFORM_UNSHARE_ID, "unshare --net: available"),
        (PLATFORM_DECK_ID, "Steam Deck"),
        (PLATFORM_GAMESCOPE_ID, "Inside gamescope"),
    ] {
        assert_eq!(sim.find(cx, id).label(), Some(label), "{id}");
    }
    assert!(
        sim.try_find(cx, PLATFORM_CHECKED_ID).is_none(),
        "no checked-at caption before the probe stamped one"
    );
    // A probe that already saw the gamescope session raises the notice at once.
    assert_eq!(sim.find(cx, GAMESCOPE_ID).role(), Some(gpui::Role::Alert));
}
