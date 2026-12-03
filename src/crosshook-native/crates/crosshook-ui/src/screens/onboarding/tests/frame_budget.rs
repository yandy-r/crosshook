//! Frame-budget gate for the readiness job (YAN-905): a large readiness
//! snapshot (cached, then live) stays within the 16 ms per-update test budget
//! of `bridge::stall` (the wizard's updates are timed, and this crate's tests
//! panic above the budget).

use crosshook_view_model::onboarding::{CheckSeverity, ReadinessCheck, ReadinessSnapshot};
use gpui::TestAppContext;

use super::support::{native, rig, tool};

/// A snapshot with `checks` failing checks and `tools` missing host tools.
fn large_snapshot(label: &str, checks: usize, tools: usize) -> ReadinessSnapshot {
    let severities = [
        CheckSeverity::Error,
        CheckSeverity::Warning,
        CheckSeverity::Info,
    ];
    ReadinessSnapshot {
        checks: (0..checks)
            .map(|n| ReadinessCheck {
                field: format!("check_{n}"),
                path: format!("/home/u/.local/share/check-{n}"),
                message: format!("Synthetic readiness check {n} needs attention"),
                severity: severities[n % severities.len()],
                remediation: Some(format!("Install synthetic-tool-{n}")),
            })
            .collect(),
        tools: (0..tools)
            .map(|n| {
                let mut row = tool(&format!("sudo pacman -S synthetic-{n}"));
                row.tool_id = format!("tool-{n}");
                row.display_name = format!("Synthetic tool {n}");
                row
            })
            .collect(),
        critical_failures: checks.div_ceil(3),
        warnings: checks / 3,
        detected_distro_family: "Arch".to_owned(),
        checked_at: Some(label.to_owned()),
        ..ReadinessSnapshot::default()
    }
}

#[gpui::test]
fn a_large_readiness_job_stays_within_the_frame_budget(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |port, _| {
        *port.cached.borrow_mut() = Some(large_snapshot("09:00", 300, 120));
    });
    rig.open(cx, None);
    native(&rig, cx);
    rig.to_review(cx);
    assert_eq!(rig.port.held(), 1, "the live probe is running");
    assert!(rig.drawn(cx, "onboarding.check.0"), "the cached rows show");

    rig.port.answer(Ok(large_snapshot("10:00", 400, 150)));
    rig.sim.render(cx);
    let (running, checks, tools) = rig.vm(cx, |vm| {
        let view = vm.readiness();
        let snapshot = view.snapshot.expect("the live snapshot");
        (view.is_running, snapshot.checks.len(), snapshot.tools.len())
    });
    assert_eq!((running, checks, tools), (false, 400, 150));

    // Running the checks again with the large snapshot on screen.
    rig.press(cx, "run-checks");
    assert!(rig.vm(cx, |vm| vm.readiness().is_running));
    rig.port.answer(Ok(large_snapshot("10:05", 400, 150)));
    rig.sim.render(cx);
    assert!(rig.drawn(cx, "onboarding.last-checked"));
}
