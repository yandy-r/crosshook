//! The review stage's readiness section: cached then live checks, a failed probe, Copy command
//! and Open docs.

use crosshook_view_model::onboarding::{OnboardingStage, SnapshotSource};
use gpui::TestAppContext;

use super::support::{failure, native, rig, snapshot, snapshot_with_tool, stage};
use crate::platform::clipboard::Clipboard as _;
use crate::screens::onboarding::{copyable, COPIED_TOAST};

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
    assert!(rig.drawn(cx, "onboarding.tool.gamescope"));
    let copy = rig.id(cx, "tool.gamescope.copy");
    assert!(!rig.focus(cx, &copy), "the install help starts closed");
    rig.press(cx, "tool.gamescope.help");
    rig.press(cx, "tool.gamescope.copy");
    assert_eq!(
        cx.read(|app| rig.clipboard.read_text(app)).as_deref(),
        Some(command)
    );
    assert!(rig.said.borrow().iter().any(|said| said == COPIED_TOAST));
    rig.press(cx, "tool.gamescope.docs");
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
        copyable(&"x".repeat(500)),
        None,
        "a cut command is not what is shown"
    );

    let rig = rig(cx, false, |port, _| {
        *port.immediate.borrow_mut() = Some(Ok(snapshot_with_tool(hostile)));
    });
    rig.open(cx, None);
    native(&rig, cx);
    rig.to_review(cx);
    rig.press(cx, "tool.gamescope.help");
    assert!(rig.drawn(cx, "onboarding.tool.gamescope"));
    let copy = rig.id(cx, "tool.gamescope.copy");
    assert!(
        !rig.focus(cx, &copy),
        "no Copy command for a hostile command"
    );
    let docs = rig.id(cx, "tool.gamescope.docs");
    assert!(rig.focus(cx, &docs), "the docs link is still offered");
}
