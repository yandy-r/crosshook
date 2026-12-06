//! The Health dashboard's accessibility tree (YAN-797): an axe-like audit of the empty and the
//! populated page, the degraded banner and the offline badge's authored name.

use gpui::{accesskit::Role, VisualTestContext};

use super::offline::{aurora_catalog, aurora_report, depth, open_dialog};
use super::*;
use crate::a11y_support::record;
use crate::screens::a11y_names::{assert_all_named, audit, named, recorded};
use crate::screens::health::offline::BADGE_ID;
use crosshook_view_model::health::dashboard::SCAN_FAILED;

fn visual(o: &Opened, cx: &mut TestAppContext) -> VisualTestContext {
    VisualTestContext::from_window(o.sim.window(), cx)
}

/// Three profiles in every status, the broken one with an offline brief, so the table, its
/// sort headers, the filter pills and the details all draw.
fn populated() -> Backend {
    Backend {
        catalog: aurora_catalog(),
        ..startup(vec![
            aurora_report(),
            report("Stale Game", Status::Stale, 1),
            report("Fine Game", Status::Healthy, 0),
        ])
    }
}

/// Selects the first row (the broken one), which draws its details.
fn select_first(o: &Opened, cx: &mut TestAppContext) {
    focus_rows(o, cx);
    o.sim.tap_key(cx, "enter");
    o.sim.render(cx);
    assert!(
        o.sim.drawn(cx, "health.details").is_some(),
        "health.details"
    );
}

/// Classic: routes.a11y.test.tsx › HealthDashboardPage accessibility › has no axe violations
/// (the empty page).
#[gpui::test]
fn the_empty_dashboard_has_no_accessibility_violations(cx: &mut TestAppContext) {
    cx.update(record);
    let o = open(cx, Backend::default());
    let mut vcx = visual(&o, cx);
    let report = audit(&mut vcx, Some("health."));
    report.assert_clean();
    assert!(report.interactive > 0, "the audit saw no control");
    let nodes = recorded(&mut vcx);
    assert_eq!(
        named(&nodes, RECHECK_ALL_ID).0,
        Role::Button,
        "Re-check All is a named button"
    );
}

/// Classic: routes.a11y.test.tsx › populated-fixture accessibility › HealthDashboardPage with
/// populated health data has no axe violations (rows, sort headers, Fix, badge).
#[gpui::test]
fn the_populated_dashboard_has_no_accessibility_violations(cx: &mut TestAppContext) {
    cx.update(record);
    let o = open(cx, populated());
    select_first(&o, cx);
    let mut vcx = visual(&o, cx);
    let report = audit(&mut vcx, Some("health."));
    report.assert_clean();
    assert!(report.interactive >= 8, "{} controls", report.interactive);

    let nodes = recorded(&mut vcx);
    for key in ["health.table.sort.1", "health.filter.broken", "health.fix"] {
        let (role, name) = named(&nodes, key);
        assert!(
            matches!(
                role,
                Role::Button | Role::RadioButton | Role::Tab | Role::ColumnHeader
            ),
            "{key} is {role:?}"
        );
        assert!(!name.trim().is_empty(), "{key} has no name");
    }
    assert_eq!(
        named(&nodes, "health.fix"),
        (Role::Button, "Fix Aurora Game".to_owned())
    );
    assert_eq!(
        named(&nodes, "health.recheck"),
        (Role::Button, "Re-check Aurora Game".to_owned())
    );
    assert!(assert_all_named(&nodes, "health.") >= 8);
}

/// Classic: routes.a11y.test.tsx › MetadataStatusBanner route integration (the degraded banner
/// is a named status the screen reader announces, not an anonymous box).
#[gpui::test]
fn the_degraded_banner_is_a_named_status(cx: &mut TestAppContext) {
    cx.update(record);
    let o = open(
        cx,
        Backend {
            startup: Some(StartupHealth::Unavailable),
            cached: Some(Err(ServiceError::new(
                ServiceErrorKind::Unavailable,
                "metadata store unavailable",
            ))),
            ..Backend::default()
        },
    );
    let mut vcx = visual(&o, cx);
    let nodes = recorded(&mut vcx);
    let (role, name) = named(&nodes, "health.degraded");
    assert!(matches!(role, Role::Status | Role::Alert), "{role:?}");
    assert!(name.starts_with("Metadata is unavailable"), "{name}");
    audit(&mut vcx, Some("health.")).assert_clean();
}

/// Classic: routes.a11y.test.tsx › HealthDashboardPage accessibility (the scan-failed banner is
/// an alert the screen reader announces, named by its text, with a named Retry beside it).
#[gpui::test]
fn the_scan_failed_alert_is_a_named_alert(cx: &mut TestAppContext) {
    cx.update(record);
    let o = open(
        cx,
        Backend {
            startup: Some(StartupHealth::Unavailable),
            cached: Some(Err(ServiceError::new(
                ServiceErrorKind::Unavailable,
                "metadata store unavailable",
            ))),
            ..Backend::default()
        },
    );
    let tx = o.backend.borrow_mut().batches.pop_front().expect("batch");
    tx.send(Err(ServiceError::new(ServiceErrorKind::Internal, "boom")))
        .unwrap();
    cx.run_until_parked();
    let mut vcx = visual(&o, cx);
    let nodes = recorded(&mut vcx);
    assert_eq!(
        named(&nodes, "health.error"),
        (Role::Alert, SCAN_FAILED.to_owned())
    );
    assert_eq!(named(&nodes, "health.retry").0, Role::Button);
    audit(&mut vcx, Some("health.")).assert_clean();
}

/// Classic: components.a11y.test.tsx › HealthBadge accessibility › interactive badge passes axe
/// and has authored name. The native badge is the offline readiness button: its name states the
/// readiness and score and that it opens the trainer info, which is a named modal dialog.
#[gpui::test]
fn the_offline_badge_has_an_authored_name_and_opens_a_named_dialog(cx: &mut TestAppContext) {
    cx.update(record);
    let o = open(cx, super::offline::aurora_profile());
    select_first(&o, cx);
    assert!(o.sim.drawn(cx, "health.offline").is_some());
    {
        let mut vcx = visual(&o, cx);
        let nodes = recorded(&mut vcx);
        assert_eq!(
            named(&nodes, BADGE_ID),
            (
                Role::Button,
                "Offline readiness: ready, score 85 of 100. Show offline trainer info".to_owned()
            )
        );
        audit(&mut vcx, Some("health.")).assert_clean();
    }

    let prefix = open_dialog(&o, cx);
    assert_eq!(depth(&o, cx), 1);
    let mut vcx = visual(&o, cx);
    let report = audit(&mut vcx, Some("overlay."));
    report.assert_clean();
    assert!(report.dialogs >= 1, "the trainer dialog is a modal dialog");
    assert!(report.interactive > 0);
    let nodes = recorded(&mut vcx);
    assert!(assert_all_named(&nodes, &prefix) > 0);
}

/// Orca on a real display (YAN-3080): gpui exposes no plain text, so the startup version scan
/// line is a Status node named by its caption, or a screen reader reads nothing there.
#[gpui::test]
fn the_startup_version_scan_line_is_a_named_status(cx: &mut TestAppContext) {
    cx.update(record);
    let mut backend = startup(vec![report("a", Status::Healthy, 0)]);
    backend.startup_versions = Some(StartupVersionScan::Complete {
        scanned: 3,
        mismatches: 2,
    });
    let o = open(cx, backend);
    let mut vcx = visual(&o, cx);
    let nodes = recorded(&mut vcx);
    assert_eq!(
        named(&nodes, "health.version-scan"),
        (
            Role::Status,
            "Startup version scan: 3 checked, 2 with a game or trainer change.".to_owned()
        )
    );
}

/// Orca on a real display (YAN-3257): gpui exposes no plain text, so the summary pills need one
/// authored name containing every visible fact.
#[gpui::test]
fn the_summary_pills_are_a_named_status(cx: &mut TestAppContext) {
    cx.update(record);
    let mut latest = summary(vec![report("a", Status::Healthy, 0)]);
    latest.validated_at = chrono::Utc::now().to_rfc3339();
    let o = open(
        cx,
        Backend {
            startup: Some(StartupHealth::Complete(latest)),
            ..Backend::default()
        },
    );
    let mut vcx = visual(&o, cx);
    let nodes = recorded(&mut vcx);
    assert_eq!(
        named(&nodes, "health.pills"),
        (
            Role::Status,
            "Last checked today. All profiles are currently healthy".to_owned()
        )
    );
}

/// Orca on a real display (YAN-3257): the validation announcement is visible text inside a
/// Status node, so it also needs the visible sentence as its authored name.
#[gpui::test]
fn the_validation_announcement_is_a_named_status(cx: &mut TestAppContext) {
    cx.update(record);
    let o = open(cx, startup(vec![report("a", Status::Broken, 1)]));
    o.sim.click(cx, RECHECK_ALL_ID);
    // The startup paint queues a quiet refresh; the explicit recheck is the newest batch.
    let tx = o.backend.borrow_mut().batches.pop_back().expect("batch");
    tx.send(Ok(summary(vec![report("a", Status::Healthy, 0)])))
        .unwrap();
    cx.run_until_parked();
    let mut vcx = visual(&o, cx);
    let nodes = recorded(&mut vcx);
    assert_eq!(
        named(&nodes, "health.announcement"),
        (
            Role::Status,
            "Validation complete. 0 broken, 0 stale, 1 healthy.".to_owned()
        )
    );
}
