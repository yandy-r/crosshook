//! Launch in the core loop (M2-09): the Hero Detail Launch button, output
//! streaming into the console drawer, exit, the diagnostic report modal, the
//! dry-run preview modal and reset, over a fake launch runner (no host tool
//! runs) with the real shell wiring.
//!
//! Classic sources: `HeroLaunchGate.tsx`, `ConsoleDrawer.tsx`,
//! `ConsoleView.tsx`, `ProfilePreviewModal.tsx`, `LaunchPanelFeedback.tsx`,
//! `LaunchSubTabs` and the Playwright "launch pipeline" and "console chrome"
//! smoke tests.

use crate::support::*;
use crosshook_view_model::launch::LaunchStatus;
use gpui::TestAppContext;

const GAME: usize = 0;

#[gpui::test]
fn the_hero_launch_button_gates_validates_and_streams_logs_into_the_console_until_exit(
    cx: &mut TestAppContext,
) {
    let h = open(cx);
    h.open_hero(cx, PROFILE);
    assert!(
        h.console_collapsed(cx),
        "the drawer starts collapsed, as Classic's"
    );

    h.sim.click(cx, "hero.launch");
    h.settle(cx, |_, _| {
        starts_with(&h.fake.calls(), &format!("start {PROFILE}"))
    });
    assert_eq!(
        h.fake.calls(),
        [
            format!("target {PROFILE}"),
            // The Overview's launch summary dry-runs the loaded target.
            format!("preview {PROFILE}"),
            format!("repair-status {PREFIX}"),
            format!("deps {PROFILE} {PREFIX}"),
            format!("validate {PROFILE} Game"),
            format!("start {PROFILE} Game"),
        ],
        "gate, then validation, then the start, in Classic's order"
    );
    assert!(matches!(h.status(cx), LaunchStatus::Running { .. }));

    h.fake.send(GAME, line("Proton: starting"));
    h.fake.send(GAME, line("Hello from the game"));
    h.settle(cx, |_, cx| {
        h.console_lines(cx, "session-1") == ["Proton: starting", "Hello from the game"]
    });

    // The child exits: the panel reports the code; the output stays.
    h.fake.send(GAME, exited(0));
    h.settle(cx, |_, cx| {
        matches!(h.status(cx), LaunchStatus::Exited { code: Some(0), .. })
    });
    assert_eq!(
        h.console_lines(cx, "session-1"),
        ["Proton: starting", "Hello from the game"]
    );
}

#[gpui::test]
fn a_diagnostic_report_opens_in_its_modal_and_closes_back_to_its_button(cx: &mut TestAppContext) {
    let h = open(cx);
    h.open_hero(cx, PROFILE);
    h.sim.click(cx, "hero.tab.2");
    assert!(
        h.sim.try_find(cx, "launch.diagnostic").is_none(),
        "no report yet"
    );

    h.sim.click(cx, "launch.game");
    h.settle(cx, |_, _| {
        starts_with(&h.fake.calls(), &format!("start {PROFILE}"))
    });
    h.fake.send(GAME, diagnostic("The game crashed at start"));
    h.settle(cx, |shell, cx| {
        shell.launch_flow().unwrap().read(cx).diagnostic().is_some()
    });
    assert_eq!(
        h.sim.find(cx, "launch.diagnostic").label(),
        Some("View diagnostic report")
    );

    h.sim.click(cx, "launch.diagnostic");
    h.settle(cx, |shell, cx| shell.overlays().depth(cx) == 1);
    assert!(
        !h.overlay_widgets(cx, "Close").is_empty(),
        "the report modal"
    );
    // Copy Report copies the sanitized report, only on request.
    assert!(h.clipboard_text(cx).is_none());
    h.click_widget(cx, "Copy Report");
    assert_eq!(
        h.clipboard_text(cx).as_deref(),
        Some("{\n  \"summary\": \"crash\"\n}")
    );
    assert!(!h.overlay_widgets(cx, "Copied!").is_empty());

    // Escape closes the modal and focus returns to its opener.
    h.sim.tap_key(cx, "escape");
    h.settle(cx, |shell, cx| shell.overlays().depth(cx) == 0);
    assert_eq!(
        h.layer_focus(cx).as_deref(),
        Some("launch.diagnostic"),
        "focus returns to the opener"
    );
}

#[gpui::test]
fn dry_run_opens_the_preview_modal_and_copies_the_command(cx: &mut TestAppContext) {
    let h = open(cx);
    h.open_hero(cx, PROFILE);
    h.sim.click(cx, "hero.tab.2");
    assert_eq!(h.sim.find(cx, "launch.preview").label(), Some("Dry-run"));

    h.sim.click(cx, "launch.preview");
    h.settle(cx, |shell, cx| shell.overlays().depth(cx) == 1);
    assert!(h.fake.calls().contains(&format!("preview {PROFILE}")));
    assert!(
        !h.overlay_widgets(cx, "Close").is_empty(),
        "the preview modal"
    );
    // The resolved command, environment and wrapper chain are shown.
    let command = h.field(cx, "Command");
    assert_eq!(
        command.value(),
        Some("WINEPREFIX=\"/pfx/bench\" /proton run /games/bench/game.exe --windowed")
    );
    assert_eq!(
        h.field(cx, "Environment").value(),
        Some("# Proton runtime (1)\nWINEPREFIX=/pfx/bench")
    );
    // Copy Command copies exactly the effective command.
    assert!(h.clipboard_text(cx).is_none());
    h.click_widget(cx, "Copy Command");
    assert_eq!(
        h.clipboard_text(cx).as_deref(),
        Some("gamemoderun /proton run /games/bench/game.exe --windowed")
    );

    // Escape closes the modal and focus returns to Dry-run.
    h.sim.tap_key(cx, "escape");
    h.settle(cx, |shell, cx| shell.overlays().depth(cx) == 0);
    assert_eq!(
        h.layer_focus(cx).as_deref(),
        Some("launch.preview"),
        "focus returns to the opener"
    );
    // A failed dry-run keeps the tab and explains.
    h.fake.0.borrow_mut().preview = Err(crosshook_view_model::ServiceError::new(
        crosshook_view_model::ServiceErrorKind::Internal,
        "/home/user/secret path",
    ));
    h.sim.click(cx, "launch.preview");
    h.settle(cx, |shell, cx| {
        !shell.launch_flow().unwrap().read(cx).preview_loading()
    });
    assert!(h.toast_shown(cx), "the fixed, path-free failure toast");
    assert_eq!(h.depth(cx), 0, "no modal for a failed dry-run");
}

#[gpui::test]
fn launch_trainer_starts_a_second_session_and_reset_asks_first(cx: &mut TestAppContext) {
    let h = open(cx);
    h.open_hero(cx, PROFILE);
    h.sim.click(cx, "hero.tab.2");
    h.sim.click(cx, "launch.game");
    h.settle(cx, |_, _| {
        starts_with(&h.fake.calls(), &format!("start {PROFILE} Game"))
    });
    h.sim.click(cx, "launch.trainer");
    h.settle(cx, |_, _| {
        starts_with(&h.fake.calls(), &format!("start {PROFILE} Trainer"))
    });
    assert!(
        h.fake.calls().contains(&format!("readiness {PROFILE}")),
        "a trainer launch checks offline readiness first"
    );
    assert!(
        h.fake
            .calls()
            .contains(&format!("validate {PROFILE} Trainer")),
        "the trainer request is validated on its own"
    );

    // Reset asks first; Escape keeps both sessions.
    h.sim.click(cx, "launch.reset");
    h.settle(cx, |shell, cx| shell.overlays().depth(cx) == 1);
    h.sim.tap_key(cx, "escape");
    h.settle(cx, |shell, cx| shell.overlays().depth(cx) == 0);
    assert!(!h.fake.calls().iter().any(|call| call.starts_with("reset")));

    // Confirmed (after the arming delay): only this profile's sessions.
    h.sim.click(cx, "launch.reset");
    h.settle(cx, |shell, cx| shell.overlays().depth(cx) == 1);
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    h.sim.tap_key(cx, "tab");
    h.sim.tap_key(cx, "enter");
    h.settle(cx, |_, _| {
        h.fake.calls().contains(&format!("reset {PROFILE}"))
    });
    assert_eq!(h.status(cx), LaunchStatus::Ready);
}

/// YAN-2791 (decided to match Classic; #865). Classic's smoke test "keeps
/// the drawer collapsed on desktop after log output arrives": a launch must
/// not open a drawer the user has collapsed. The status line reports the
/// output, and the session's ring receives it whatever the drawer does.
#[gpui::test]
fn a_launch_leaves_the_collapsed_console_drawer_collapsed(cx: &mut TestAppContext) {
    let h = open(cx);
    h.open_hero(cx, PROFILE);
    assert!(h.console_collapsed(cx));
    h.sim.click(cx, "hero.launch");
    h.settle(cx, |_, _| {
        starts_with(&h.fake.calls(), &format!("start {PROFILE}"))
    });
    h.fake.send(GAME, line("Hello from the game"));
    h.settle(cx, |_, cx| {
        h.console_lines(cx, "session-1") == ["Hello from the game"]
    });
    // Frames, a clock step and more output later, the drawer is still the
    // user's saved choice.
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    h.fake.send(GAME, line("Second line"));
    h.settle(cx, |_, cx| {
        h.console_lines(cx, "session-1") == ["Hello from the game", "Second line"]
    });
    h.sim.render(cx);
    assert!(
        h.console_collapsed(cx),
        "a launch opened the collapsed drawer (Classic keeps it collapsed)"
    );
}
