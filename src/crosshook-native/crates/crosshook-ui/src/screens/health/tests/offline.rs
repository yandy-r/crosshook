//! Offline readiness on the page and the offline trainer dialog: the badge opens it,
//! focus stays inside, Escape and B close it, and its actions reach the adapters.

use crosshook_view_model::health::offline::TrainerType;
use crosshook_view_model::health::OfflineBrief;
use crosshook_widgets::overlay::DismissOverlayBack;

use super::*;
use crate::screens::health::offline::BADGE_ID;
use crate::screens::health::trainer_info::{CLOSE, COPY, GUIDE, GUIDE_URL, VERIFY};

/// A broken profile whose offline brief reads 85 of 100, ready.
pub(super) fn aurora_report() -> Report {
    let mut r = report("Aurora Game", Status::Broken, 1);
    r.offline = Some(OfflineBrief {
        score: 85,
        readiness_state: "ready".into(),
        trainer_type: "aurora".into(),
        blocking_reasons: vec!["Trainer hash not verified".into()],
        checked_at: "2026-12-01T00:00:00Z".into(),
        uncached: false,
    });
    r
}

pub(super) fn aurora_catalog() -> TrainerCatalog {
    TrainerCatalog {
        types: vec![TrainerType {
            id: "aurora".into(),
            display_name: "Aurora".into(),
            offline_capability: "conditional_key".into(),
            info_modal: Some("aurora_offline_setup".into()),
            ..TrainerType::default()
        }],
        steam_deck: false,
    }
}

pub(super) fn aurora_profile() -> Backend {
    Backend {
        catalog: aurora_catalog(),
        ..startup(vec![aurora_report()])
    }
}

pub(super) fn depth(o: &Opened, cx: &mut TestAppContext) -> usize {
    o.harness.read_with(cx, |h, cx| h.overlays.depth(cx))
}

/// Shows the profile's details and opens the dialog from its offline badge.
pub(super) fn open_dialog(o: &Opened, cx: &mut TestAppContext) -> String {
    let selected = o
        .harness
        .read_with(cx, |h, cx| h.screen.read(cx).selected().is_some());
    if !selected {
        focus_rows(o, cx);
        o.sim.tap_key(cx, "enter");
    }
    o.sim.render(cx);
    assert!(
        o.sim.drawn(cx, "health.offline").is_some(),
        "the offline section"
    );
    o.sim.click(cx, BADGE_ID);
    cx.run_until_parked();
    o.sim.render(cx);
    let id = o
        .harness
        .read_with(cx, |h, cx| h.screen.read(cx).trainer_info_modal())
        .expect("the dialog opened");
    format!("overlay.{}.", id.get())
}

fn focused(o: &Opened, cx: &mut TestAppContext) -> String {
    format!("{:?}", o.sim.focus_path(cx).and_then(|p| p.last().cloned()))
}

#[gpui::test]
fn the_badge_opens_the_dialog_which_traps_focus_and_closes_on_escape_and_b(
    cx: &mut TestAppContext,
) {
    let o = open(cx, aurora_profile());
    assert_eq!(depth(&o, cx), 0);
    let prefix = open_dialog(&o, cx);
    assert_eq!(depth(&o, cx), 1);
    assert!(
        model(&o, cx, HealthDashboard::trainer_catalog_loaded),
        "the catalog is read"
    );
    assert!(o.sim.drawn(cx, "health.trainer-info.hash").is_some());
    assert!(
        focused(&o, cx).contains(&format!("{prefix}{CLOSE}")),
        "{}",
        focused(&o, cx)
    );
    for _ in 0..6 {
        o.sim.tap_key(cx, "tab");
        let now = focused(&o, cx);
        assert!(now.contains(&prefix), "focus left the dialog: {now}");
    }
    o.sim.tap_key(cx, "escape");
    cx.run_until_parked();
    assert_eq!(depth(&o, cx), 0, "Escape closes it");

    open_dialog(&o, cx);
    assert_eq!(depth(&o, cx), 1);
    cx.update_window(o.sim.window(), |_, window, cx| {
        window.dispatch_action(Box::new(DismissOverlayBack), cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(depth(&o, cx), 0, "B closes it");
    assert_eq!(
        o.backend.borrow().hashes.len(),
        0,
        "opening it computes nothing"
    );
}

#[gpui::test]
fn verify_copy_and_the_guide_go_through_the_service_and_adapters(cx: &mut TestAppContext) {
    let mut backend = aurora_profile();
    backend.hash = Some(Ok(HashCheck {
        hash: "ab12cd".into(),
        from_cache: true,
        file_size: 2048,
        uncached: false,
    }));
    let o = open(cx, backend);
    let prefix = open_dialog(&o, cx);
    o.sim.click(cx, format!("{prefix}{VERIFY}"));
    cx.run_until_parked();
    assert_eq!(o.backend.borrow().hashes, ["Aurora Game"]);
    assert!(model(&o, cx, |vm| matches!(
        vm.hash_check("Aurora Game"),
        Some(Some(Ok(_)))
    )));
    o.sim.render(cx);
    o.sim.click(cx, format!("{prefix}{COPY}"));
    let copied = cx.read(|cx| o.clipboard.read_text(cx)).expect("copied");
    assert!(copied.contains("SHA-256 ab12cd"), "{copied}");
    assert!(
        copied.contains("Aurora: Works offline after offline keys"),
        "{copied}"
    );
    o.sim.click(cx, format!("{prefix}{GUIDE}"));
    cx.run_until_parked();
    assert_eq!(*o.links.0.borrow(), [GUIDE_URL]);
    o.sim.click(cx, format!("{prefix}{CLOSE}"));
    cx.run_until_parked();
    assert_eq!(depth(&o, cx), 0);
}

#[gpui::test]
fn verify_keeps_focus_while_hashing_and_after_the_result(cx: &mut TestAppContext) {
    let (complete, pending) = oneshot::channel();
    let o = open(
        cx,
        Backend {
            pending_hash: Some(pending),
            ..aurora_profile()
        },
    );
    let prefix = open_dialog(&o, cx);
    let verify = crosshook_widgets::focus::FocusId::from(format!("{prefix}{VERIFY}"));
    cx.update_window(o.sim.window(), |_, window, cx| {
        o.harness.update(cx, |h, cx| {
            assert!(h.focus.focus_and_reveal(&verify, window, cx));
        });
    })
    .unwrap();
    o.sim.tap_key(cx, "enter");
    o.sim.render(cx);
    assert!(model(&o, cx, |vm| matches!(
        vm.hash_check("Aurora Game"),
        Some(None)
    )));
    assert!(
        focused(&o, cx).contains(verify.as_str()),
        "{}",
        focused(&o, cx)
    );
    o.sim.tap_key(cx, "enter");
    assert_eq!(o.backend.borrow().hashes, ["Aurora Game"]);
    assert!(cx.read(|cx| o.clipboard.read_text(cx)).is_none());

    complete.send(Err(cancelled())).unwrap();
    cx.run_until_parked();
    o.sim.render(cx);
    assert!(
        focused(&o, cx).contains(verify.as_str()),
        "{}",
        focused(&o, cx)
    );
    o.sim.tap_key(cx, "tab");
    assert!(focused(&o, cx).contains(&format!("{prefix}{COPY}")));
}

#[gpui::test]
fn the_offline_column_shows_the_merged_readiness_and_sorts(cx: &mut TestAppContext) {
    let o = open(cx, aurora_profile());
    o.harness.read_with(cx, |h, cx| {
        let now = chrono::Local::now().fixed_offset();
        let rows = crate::screens::health::table::rows(h.screen.read(cx).model(), now);
        assert_eq!(rows[0].offline.as_ref().map(|r| r.score), Some(85));
    });
    o.sim.click(cx, "health.table.sort.8");
    let sort = model(&o, cx, HealthDashboard::sort);
    assert_eq!(sort.field, SortField::OfflineScore);
}
