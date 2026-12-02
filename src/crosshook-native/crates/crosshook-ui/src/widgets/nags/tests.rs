//! Nag banner tests (`#[gpui::test]`): what each surface shows, the
//! dismissal through the board, the Tab order against a page's own control,
//! the copy action and the idle frame, over the shared test host.

use std::cell::RefCell;
use std::rc::Rc;

use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::nags::NagId;
use crosshook_widgets::overlay::Politeness;
use gpui::{Bounds, Pixels, TestAppContext};

use crate::platform::clipboard::{Clipboard, SystemClipboard};
use crate::screens::nag_board::fake::{inputs, Script};
use crate::widgets::harness::{self, Page, ProbingPort, PAGE_BUTTON_ID};
use crate::widgets::platform_banner::PLATFORM_STATUS_ID;

#[gpui::test]
fn stack_renders_each_nag_with_a_status_role_and_a_labelled_dismiss_button(
    cx: &mut TestAppContext,
) {
    // Before the probe answers, the stack is empty; the page itself renders.
    {
        let (sim, _view, _board) = harness::open(cx, Page::Library, Rc::new(ProbingPort));
        assert!(
            sim.try_find(cx, "nag.umu_run").is_none(),
            "no nag before the probe answered"
        );
        assert!(sim.try_find(cx, "nag.steam_deck_caveats").is_none());
        assert!(sim.try_find(cx, PAGE_BUTTON_ID).is_some());
    }

    let script = Rc::new(RefCell::new(Script {
        inputs: inputs(),
        ..Script::default()
    }));
    let (sim, view, _board) = harness::open(cx, Page::Library, harness::scripted(script.clone()));

    // Library: the umu nag and the Steam Deck caveats, nothing else.
    let umu = sim.find(cx, "nag.umu_run");
    assert_eq!(umu.role(), Some(gpui::Role::Status));
    assert_eq!(umu.label(), Some("Install umu-launcher on the host"));
    let dismiss = sim.find(cx, "nag.umu_run.dismiss");
    assert_eq!(dismiss.role(), Some(gpui::Role::Button));
    assert_eq!(dismiss.label(), Some("Dismiss umu install tip"));
    assert_ne!(dismiss.disabled(), Some(true), "enabled");
    let copy = sim.find(cx, "nag.umu_run.copy");
    assert_eq!(copy.role(), Some(gpui::Role::Button));
    assert_eq!(copy.label(), Some("Copy install command"));
    let deck = sim.find(cx, "nag.steam_deck_caveats");
    assert_eq!(deck.role(), Some(gpui::Role::Status));
    assert_eq!(deck.label(), Some("Steam Deck caveats"));
    assert_eq!(
        sim.find(cx, "nag.steam_deck_caveats.dismiss").label(),
        Some("Dismiss Steam Deck caveats")
    );
    assert!(
        sim.try_find(cx, "nag.steam_deck_caveats.copy").is_none(),
        "the caveats have no command to copy"
    );
    assert!(
        sim.try_find(cx, "nag.winetricks").is_none(),
        "the Library does not list tools"
    );

    // Host tools: every nag, and a tool without guidance has no copy button.
    harness::show(&view, &sim, cx, Page::HostTools);
    let tool = sim.find(cx, "nag.winetricks");
    assert_eq!(tool.role(), Some(gpui::Role::Status));
    assert_eq!(tool.label(), Some("Winetricks is missing"));
    assert_eq!(
        sim.find(cx, "nag.winetricks.dismiss").label(),
        Some("Dismiss Winetricks reminder")
    );
    assert!(
        sim.try_find(cx, "nag.winetricks.copy").is_none(),
        "no command, no copy button"
    );
    assert_eq!(sim.find(cx, "nag.umu_run").role(), Some(gpui::Role::Status));

    // Launch: the umu nag only when the launch runs through umu; the caveats
    // always; an optional tool without guidance never.
    harness::show(&view, &sim, cx, Page::Launch(None));
    assert!(
        sim.try_find(cx, "nag.umu_run").is_none(),
        "no umu banner for a launch that does not run through umu"
    );
    assert_eq!(
        sim.find(cx, "nag.steam_deck_caveats").role(),
        Some(gpui::Role::Status)
    );
    harness::show(&view, &sim, cx, Page::Launch(Some(LaunchMethod::ProtonRun)));
    assert_eq!(
        sim.find(cx, "nag.umu_run").role(),
        Some(gpui::Role::Status),
        "the umu banner for proton_run"
    );
    assert_eq!(
        sim.find(cx, "nag.steam_deck_caveats").role(),
        Some(gpui::Role::Status)
    );
    assert!(sim.try_find(cx, "nag.winetricks").is_none());

    // Settings: none.
    harness::show(&view, &sim, cx, Page::Settings);
    for id in ["nag.umu_run", "nag.steam_deck_caveats", "nag.winetricks"] {
        assert!(sim.try_find(cx, id).is_none(), "{id} on Settings");
    }
    assert!(sim.try_find(cx, PAGE_BUTTON_ID).is_some());
    assert_eq!(harness::calls(&script), ["load"], "showing is read-only");
}

#[gpui::test]
fn dismissing_hides_the_banner_in_the_same_frame(cx: &mut TestAppContext) {
    let script = Rc::new(RefCell::new(Script {
        inputs: inputs(),
        ..Script::default()
    }));
    let (sim, view, _board) = harness::open(cx, Page::Library, harness::scripted(script.clone()));
    // The click hides the nag in the frame after it; the other nag stays.
    sim.click(cx, "nag.umu_run.dismiss");
    assert!(
        sim.try_find(cx, "nag.umu_run").is_none(),
        "hidden in the frame after the click"
    );
    assert!(sim.try_find(cx, "nag.umu_run.dismiss").is_none());
    assert!(
        sim.try_find(cx, "nag.steam_deck_caveats").is_some(),
        "the other nag stays"
    );
    assert_eq!(script.borrow().dismissed, [NagId::UmuInstall]);
    assert_eq!(harness::calls(&script), ["load", "dismiss"]);
    assert!(
        harness::announced(&view, cx).is_empty(),
        "a dismissal that was written is silent"
    );

    // A write that fails brings the nag back and raises the error toast once.
    let script = Rc::new(RefCell::new(Script {
        inputs: inputs(),
        fail_writes: true,
        ..Script::default()
    }));
    let (sim, view, _board) = harness::open(cx, Page::Library, harness::scripted(script.clone()));
    sim.click(cx, "nag.umu_run.dismiss");
    assert!(
        sim.try_find(cx, "nag.umu_run").is_some(),
        "the nag is shown again"
    );
    assert_eq!(
        sim.find(cx, "nag.umu_run.dismiss").label(),
        Some("Dismiss umu install tip"),
        "with its control"
    );
    assert_eq!(
        harness::announced(&view, cx),
        [("Tip not dismissed".to_owned(), Politeness::Assertive)],
        "one error toast, nothing else"
    );
    assert_eq!(script.borrow().dismissed, [NagId::UmuInstall]);
}

#[gpui::test]
fn tab_walks_the_banner_actions_in_show_order_before_the_page_control(cx: &mut TestAppContext) {
    // This is the path the shell's D-pad and A take: the shell turns pad
    // intents into these keystrokes (the D-pad and the stick are the arrow
    // keys, A is Enter), so the controls reached this way are the ones a pad
    // lands on, in the order a page builds them.
    let script = Rc::new(RefCell::new(Script {
        inputs: inputs(),
        ..Script::default()
    }));
    let (sim, _view, _board) = harness::open(cx, Page::Library, harness::scripted(script.clone()));

    // Forward: Copy, Dismiss, the next banner's Dismiss, then the page's own control.
    sim.tap_key(cx, "tab");
    harness::assert_focused(&sim, cx, "nag.umu_run.copy");
    sim.tap_key(cx, "tab");
    harness::assert_focused(&sim, cx, "nag.umu_run.dismiss");
    sim.tap_key(cx, "tab");
    harness::assert_focused(&sim, cx, "nag.steam_deck_caveats.dismiss");
    sim.tap_key(cx, "tab");
    harness::assert_focused(&sim, cx, PAGE_BUTTON_ID);

    // Back the same way.
    sim.tap_key(cx, "shift-tab");
    harness::assert_focused(&sim, cx, "nag.steam_deck_caveats.dismiss");
    sim.tap_key(cx, "shift-tab");
    harness::assert_focused(&sim, cx, "nag.umu_run.dismiss");

    // Enter on the focused Dismiss hides that banner, and only that one.
    sim.tap_key(cx, "enter");
    assert!(sim.try_find(cx, "nag.umu_run").is_none());
    assert!(sim.try_find(cx, "nag.steam_deck_caveats").is_some());
    assert_eq!(script.borrow().dismissed, [NagId::UmuInstall]);

    // The control that vanished held focus: the layer repairs it to the
    // zone's first control, the next banner's Dismiss.
    sim.render(cx);
    harness::assert_focused(&sim, cx, "nag.steam_deck_caveats.dismiss");
}

#[gpui::test]
fn copying_the_install_command_fills_the_clipboard_and_toasts(cx: &mut TestAppContext) {
    let script = Rc::new(RefCell::new(Script {
        inputs: inputs(),
        ..Script::default()
    }));
    let (sim, view, _board) = harness::open(cx, Page::Library, harness::scripted(script.clone()));
    sim.click(cx, "nag.umu_run.copy");
    let copied = cx.update(|cx| SystemClipboard.read_text(cx));
    assert_eq!(
        copied.as_deref(),
        Some("sudo pacman -S umu-launcher"),
        "the command as the catalog gives it"
    );
    assert_eq!(
        harness::announced(&view, cx),
        [("Install command copied".to_owned(), Politeness::Polite)],
        "one info toast, nothing else"
    );
    assert!(
        sim.try_find(cx, "nag.umu_run").is_some(),
        "copying is not dismissing"
    );
    assert_eq!(harness::calls(&script), ["load"], "no port call");
}

#[gpui::test]
fn nothing_redraws_or_calls_the_port_while_idle(cx: &mut TestAppContext) {
    let script = Rc::new(RefCell::new(Script {
        inputs: inputs(),
        ..Script::default()
    }));
    let (sim, view, _board) = harness::open(cx, Page::HostTools, harness::scripted(script.clone()));
    let banners = ["nag.umu_run", "nag.steam_deck_caveats", "nag.winetricks"];
    let before: Vec<Bounds<Pixels>> = banners
        .iter()
        .map(|id| sim.find(cx, *id).bounds())
        .collect();
    for _ in 0..20 {
        sim.render(cx);
    }
    assert_eq!(harness::calls(&script), ["load"], "no port call while idle");
    for (id, bounds) in banners.iter().zip(&before) {
        assert_eq!(&sim.find(cx, *id).bounds(), bounds, "{id} moved");
    }
    assert!(harness::announced(&view, cx).is_empty());

    // The same for the platform strip.
    harness::show(&view, &sim, cx, Page::Platform);
    let before = sim.find(cx, PLATFORM_STATUS_ID).bounds();
    for _ in 0..20 {
        sim.render(cx);
    }
    assert_eq!(harness::calls(&script), ["load"]);
    assert_eq!(sim.find(cx, PLATFORM_STATUS_ID).bounds(), before);
}
