//! The review stage's readiness section: cached then live checks, a failed probe, Copy command
//! and Open docs.

use std::rc::Rc;

use crosshook_view_model::onboarding::{
    CheckSeverity, OnboardingStage, ReadinessCheck, SnapshotSource,
};
use crosshook_widgets::overlay::Politeness;
use gpui::TestAppContext;

use super::support::{
    failure, native, rig, snapshot, snapshot_with_guidance, snapshot_with_tool, stage, tool,
};
use crate::platform::clipboard::Clipboard as _;
use crate::screens::onboarding::buttons::COPIED_TOAST;
use crate::screens::onboarding::display::{copyable, MAX_COMMAND, MAX_ROWS};
use crate::screens::onboarding::review::{CHECKING_HINT, UPDATING_MARKER};
use crate::screens::onboarding::CHECKS_FAILED_ANNOUNCEMENT;

#[gpui::test]
fn the_cached_snapshot_shows_before_the_probe_answers_then_live_results_replace_it(
    cx: &mut TestAppContext,
) {
    let rig = rig(cx, false, |port, _| {
        *port.cached.borrow_mut() = Some(snapshot("09:00"));
    });
    rig.open(cx, None);
    native(&rig, cx);
    rig.to_review(cx);
    assert_eq!(stage(&rig, cx), OnboardingStage::Review);
    assert_eq!(rig.port.held(), 1, "the probe has not answered");
    let (source, running, stamp) = rig.vm(cx, |vm| {
        let view = vm.readiness();
        (
            view.source,
            view.is_running,
            view.last_checked.map(str::to_owned),
        )
    });
    assert_eq!(
        (source, running, stamp.as_deref()),
        (Some(SnapshotSource::Cached), true, Some("09:00"))
    );
    assert!(
        rig.drawn(cx, "onboarding.check.0"),
        "the cached rows are drawn"
    );
    assert!(
        !rig.drawn(cx, "onboarding.last-checked"),
        "no stamp while running"
    );
    let run_checks = rig.id(cx, "run-checks");
    assert!(
        !rig.focus(cx, &run_checks),
        "Run Checks is disabled while running"
    );

    let mut live = snapshot("10:00");
    live.checks.push(live.checks[0].clone());
    rig.port.answer(Ok(live));
    rig.sim.render(cx);
    let source = rig.vm(cx, |vm| (vm.readiness().source, vm.readiness().is_running));
    assert_eq!(source, (Some(SnapshotSource::Live), false));
    assert!(
        rig.drawn(cx, "onboarding.check.1"),
        "the live rows replace the cached ones"
    );
    assert!(rig.drawn(cx, "onboarding.last-checked"));
}

#[gpui::test]
fn a_failed_probe_keeps_the_snapshot_with_a_stale_note_and_retry(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |port, _| {
        *port.cached.borrow_mut() = Some(snapshot("09:00"));
    });
    rig.open(cx, None);
    native(&rig, cx);
    rig.to_review(cx);
    rig.port.answer(Err(failure("boom")));
    rig.sim.render(cx);
    assert!(rig.vm(cx, |vm| vm.readiness().is_stale));
    assert!(rig.drawn(cx, "onboarding.checks-note"));
    assert!(rig.drawn(cx, "onboarding.check.0"), "the snapshot stays");
    rig.press(cx, "retry");
    assert_eq!(rig.port.probes.get(), 2, "Retry probes again");
    assert!(rig.vm(cx, |vm| vm.readiness().is_running));
}

#[gpui::test]
fn without_any_snapshot_a_failed_probe_does_not_block_saving(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |port, _| {
        *port.immediate.borrow_mut() = Some(Err(failure("no metadata store")));
    });
    rig.open(cx, None);
    rig.fill_native(cx);
    rig.to_review(cx);
    assert!(rig.vm(cx, |vm| vm.readiness().snapshot.is_none()));
    assert!(rig.drawn(cx, "onboarding.checks-note"));
    assert!(!rig.drawn(cx, "onboarding.check.0"));
    let save = rig.id(cx, "save");
    assert!(rig.focus(cx, &save), "Save stays available");
}

#[gpui::test]
fn copy_command_writes_the_clipboard_and_toasts_and_docs_open_through_the_link_seam(
    cx: &mut TestAppContext,
) {
    let command = "sudo pacman -S gamescope";
    let rig = rig(cx, false, |port, _| {
        *port.immediate.borrow_mut() = Some(Ok(snapshot_with_tool(command)));
    });
    rig.open(cx, None);
    native(&rig, cx);
    rig.to_review(cx);
    assert!(rig.drawn(cx, "onboarding.tool.0"));
    let copy = rig.id(cx, "tool.0.copy");
    assert!(!rig.focus(cx, &copy), "the install help starts closed");
    rig.press(cx, "tool.0.help");
    rig.press(cx, "tool.0.copy");
    assert_eq!(
        cx.read(|app| rig.clipboard.read_text(app)).as_deref(),
        Some(command)
    );
    assert!(rig.said.borrow().iter().any(|said| said == COPIED_TOAST));
    rig.press(cx, "tool.0.docs");
    assert_eq!(
        *rig.links.0.borrow(),
        ["https://github.com/ValveSoftware/gamescope"]
    );
}

#[gpui::test]
fn a_command_the_sanitizer_would_change_offers_no_copy(cx: &mut TestAppContext) {
    let hostile = "sudo \u{202e}pacman -S gamescope";
    assert_eq!(copyable(hostile), None);
    assert_eq!(copyable("line one\nline two"), None);
    assert_eq!(copyable("   "), None);
    assert_eq!(
        copyable("sudo pacman -S gamescope"),
        Some("sudo pacman -S gamescope")
    );
    assert_eq!(
        copyable(&"x".repeat(MAX_COMMAND + 1)),
        None,
        "a cut command is not what is shown"
    );
    assert!(
        copyable(&"x".repeat(500)).is_some(),
        "a long command that fits is copyable"
    );

    let rig = rig(cx, false, |port, _| {
        *port.immediate.borrow_mut() = Some(Ok(snapshot_with_tool(hostile)));
    });
    rig.open(cx, None);
    native(&rig, cx);
    rig.to_review(cx);
    rig.press(cx, "tool.0.help");
    assert!(rig.drawn(cx, "onboarding.tool.0"));
    let copy = rig.id(cx, "tool.0.copy");
    assert!(
        !rig.focus(cx, &copy),
        "no Copy command for a hostile command"
    );
    let docs = rig.id(cx, "tool.0.docs");
    assert!(rig.focus(cx, &docs), "the docs link is still offered");
}

#[gpui::test]
fn a_lookalike_command_offers_no_copy_but_keeps_its_docs(cx: &mut TestAppContext) {
    // A no-break space and a Cyrillic letter pass the text sanitizer but read differently
    // from what a shell would run.
    for hostile in [
        "sudo\u{a0}pacman -S gamescope",
        "sudo pacman -S g\u{0430}mescope",
    ] {
        assert_eq!(copyable(hostile), None, "{hostile:?}");
        let rig = rig(cx, false, |port, _| {
            *port.immediate.borrow_mut() = Some(Ok(snapshot_with_tool(hostile)));
        });
        rig.open(cx, None);
        native(&rig, cx);
        rig.to_review(cx);
        rig.press(cx, "tool.0.help");
        let copy = rig.id(cx, "tool.0.copy");
        assert!(!rig.focus(cx, &copy), "no Copy for {hostile:?}");
        let docs = rig.id(cx, "tool.0.docs");
        assert!(rig.focus(cx, &docs));
        rig.press(cx, "tool.0.help");
    }
}

#[gpui::test]
fn two_tools_with_one_id_have_separate_controls(cx: &mut TestAppContext) {
    let mut snapshot = snapshot_with_tool("sudo pacman -S gamescope");
    let mut second = tool("sudo pacman -S gamescope-git");
    second.docs_url = None;
    snapshot.tools.push(second);
    let rig = rig(cx, false, |port, _| {
        *port.immediate.borrow_mut() = Some(Ok(snapshot));
    });
    rig.open(cx, None);
    native(&rig, cx);
    rig.to_review(cx);
    rig.press(cx, "tool.1.help");
    let (first_copy, second_copy) = (rig.id(cx, "tool.0.copy"), rig.id(cx, "tool.1.copy"));
    assert!(
        !rig.focus(cx, &first_copy),
        "only the second tool's help is open"
    );
    assert!(rig.focus(cx, &second_copy));
    rig.sim.tap_key(cx, "enter");
    assert_eq!(
        cx.read(|app| rig.clipboard.read_text(app)).as_deref(),
        Some("sudo pacman -S gamescope-git")
    );
}

#[gpui::test]
fn umu_guidance_and_deck_caveats_show_with_copy_and_docs_and_no_dismissal_without_a_board(
    cx: &mut TestAppContext,
) {
    let command = "pipx install umu-launcher";
    let rig = rig(cx, true, |port, _| {
        *port.immediate.borrow_mut() = Some(Ok(snapshot_with_guidance(Some(command), 2)));
    });
    rig.open(cx, None);
    native(&rig, cx);
    rig.to_review(cx);
    for selector in [
        "onboarding.umu",
        "onboarding.deck",
        "onboarding.deck.item.0",
        "onboarding.deck.item.1",
    ] {
        assert!(rig.drawn(cx, selector), "{selector}");
    }
    assert!(!rig.drawn(cx, "onboarding.deck.item.2"));
    rig.press(cx, "umu.copy");
    assert_eq!(
        cx.read(|app| rig.clipboard.read_text(app)).as_deref(),
        Some(command)
    );
    assert!(rig.said.borrow().iter().any(|said| said == COPIED_TOAST));
    rig.press(cx, "umu.docs");
    rig.press(cx, "deck.docs");
    assert_eq!(
        *rig.links.0.borrow(),
        [
            "https://github.com/Open-Wine-Components/umu-launcher",
            "https://github.com/ValveSoftware/gamescope/issues"
        ]
    );
    for suffix in ["umu.dismiss", "deck.dismiss", "dismiss"] {
        let id = rig.id(cx, suffix);
        assert!(
            !rig.focus(cx, &id),
            "no Dismiss without a nag board: {suffix}"
        );
    }
}

#[gpui::test]
fn an_unsafe_umu_command_is_not_copyable_and_a_missing_command_or_link_draws_less(
    cx: &mut TestAppContext,
) {
    let mut guidance = snapshot_with_guidance(Some("pipx\u{a0}install umu-launcher"), 0);
    let rig = rig(cx, false, |port, _| {
        *port.immediate.borrow_mut() = Some(Ok(guidance.clone()));
    });
    rig.open(cx, None);
    native(&rig, cx);
    rig.to_review(cx);
    let copy = rig.id(cx, "umu.copy");
    assert!(!rig.focus(cx, &copy));
    let docs = rig.id(cx, "umu.docs");
    assert!(rig.focus(cx, &docs));

    guidance.umu_guidance.as_mut().unwrap().install_command = None;
    guidance.umu_guidance.as_mut().unwrap().docs_url = None;
    let again = super::support::rig(cx, false, |port, _| {
        *port.immediate.borrow_mut() = Some(Ok(guidance));
    });
    again.open(cx, None);
    native(&again, cx);
    again.to_review(cx);
    assert!(
        again.drawn(cx, "onboarding.umu"),
        "the description still shows"
    );
    let docs = again.id(cx, "umu.docs");
    assert!(!again.focus(cx, &docs));
}

#[gpui::test]
fn the_deck_caveat_list_and_the_checks_are_capped_with_a_count(cx: &mut TestAppContext) {
    let mut snapshot = snapshot_with_guidance(None, MAX_ROWS + 5);
    snapshot.checks = (0..MAX_ROWS + 3)
        .map(|n| ReadinessCheck {
            field: String::new(),
            path: String::new(),
            message: format!("check {n}"),
            severity: CheckSeverity::Info,
            remediation: None,
        })
        .collect();
    let rig = rig(cx, false, |port, _| {
        *port.immediate.borrow_mut() = Some(Ok(snapshot));
    });
    rig.open(cx, None);
    native(&rig, cx);
    rig.to_review(cx);
    assert!(rig.drawn(cx, "onboarding.check.199"));
    assert!(!rig.drawn(cx, "onboarding.check.200"));
    assert!(rig.drawn(cx, "onboarding.checks-more"), "3 more not shown");
    assert!(rig.drawn(cx, "onboarding.deck.item.199"));
    assert!(!rig.drawn(cx, "onboarding.deck.item.200"));
    assert!(
        rig.drawn(cx, "onboarding.deck.items-more"),
        "5 more not shown"
    );
}

#[gpui::test]
fn with_no_snapshot_a_running_probe_says_checking_and_a_cached_one_says_updating(
    cx: &mut TestAppContext,
) {
    assert_eq!(CHECKING_HINT, "Checking your system...");
    assert_eq!(UPDATING_MARKER, "Updating...");
    let rig = rig(cx, false, |_, _| {});
    rig.open(cx, None);
    native(&rig, cx);
    rig.to_review(cx);
    assert_eq!(rig.port.held(), 1, "the probe has not answered");
    assert!(rig.drawn(cx, "onboarding.checking"));
    assert!(
        !rig.drawn(cx, "onboarding.run-hint"),
        "not the Run Checks hint"
    );
    assert!(!rig.drawn(cx, "onboarding.updating"));

    rig.port.answer(Ok(snapshot("10:00")));
    rig.sim.render(cx);
    assert!(!rig.drawn(cx, "onboarding.checking"));
    assert!(!rig.drawn(cx, "onboarding.updating"));
    assert!(rig.drawn(cx, "onboarding.check.0"));

    let cached = super::support::rig(cx, false, |port, _| {
        *port.cached.borrow_mut() = Some(snapshot("09:00"));
    });
    cached.open(cx, None);
    native(&cached, cx);
    cached.to_review(cx);
    assert!(
        cached.drawn(cx, "onboarding.updating"),
        "a snapshot refreshes"
    );
    assert!(!cached.drawn(cx, "onboarding.checking"));
}

#[gpui::test]
fn a_probe_that_fails_with_nothing_cached_says_not_available(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |_, _| {});
    rig.open(cx, None);
    native(&rig, cx);
    rig.to_review(cx);
    rig.port.answer(Err(failure("no store")));
    rig.sim.render(cx);
    assert!(!rig.drawn(cx, "onboarding.checking"));
    assert!(rig.drawn(cx, "onboarding.unavailable"));
}

/// The polite region's text once the live region's pacing (a minimum time between messages) has
/// let a queued message through.
fn polite(rig: &super::support::Rig, cx: &mut TestAppContext) -> Option<String> {
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    rig.read(cx, |wizard, app| {
        wizard
            .editor
            .read(app)
            .announcer()
            .current(Politeness::Polite, app)
            .map(|message| message.text.to_string())
    })
}

#[gpui::test]
fn the_end_of_a_probe_is_announced_politely(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |_, _| {});
    rig.open(cx, None);
    native(&rig, cx);
    rig.to_review(cx);
    rig.port.answer(Ok(snapshot("10:00")));
    rig.sim.render(cx);
    let said = polite(&rig, cx).expect("an announcement");
    assert!(said.starts_with("System checks finished."), "{said}");

    rig.press(cx, "run-checks");
    rig.port.answer(Err(failure("boom")));
    rig.sim.render(cx);
    assert_eq!(
        polite(&rig, cx).as_deref(),
        Some(CHECKS_FAILED_ANNOUNCEMENT)
    );
}

#[gpui::test]
fn the_display_model_is_built_when_readiness_changes_not_every_frame(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |port, _| {
        *port.cached.borrow_mut() = Some(snapshot_with_tool("sudo pacman -S gamescope"));
    });
    rig.open(cx, None);
    native(&rig, cx);
    rig.to_review(cx);
    let display = |rig: &super::support::Rig, cx: &TestAppContext| {
        rig.read(cx, |wizard, _| wizard.display.clone())
    };
    let before = display(&rig, cx);
    assert!(!before.groups.is_empty(), "the cached tools are modelled");
    for _ in 0..3 {
        rig.sim.render(cx);
    }
    rig.press(cx, "tool.0.help");
    assert!(
        Rc::ptr_eq(&before, &display(&rig, cx)),
        "frames and help toggles do not rebuild it"
    );

    rig.port
        .answer(Ok(snapshot_with_tool("sudo pacman -S gamescope")));
    rig.sim.render(cx);
    assert!(
        !Rc::ptr_eq(&before, &display(&rig, cx)),
        "an answer rebuilds it"
    );
}
