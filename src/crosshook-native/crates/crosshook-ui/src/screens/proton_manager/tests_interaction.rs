//! Proton Manager interaction tests (YAN-905): Escape and gamepad B on the uninstall
//! confirmation and the migration review, refused uninstall plans, removals and migration
//! applies as the page shows them, and the keyboard and controller walk through the page.

use crosshook_view_model::proton_manager::migration::{ReviewNotice, ReviewPhase};
use crosshook_view_model::proton_manager::Banner;
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use crosshook_widgets::overlay::DismissOverlayBack;
use gpui::{Entity, TestAppContext, VisualTestContext};

use super::tests::{
    depth, focus, modal_id, open_review, open_with, screen, stale, with_tool, Backend, TOOL,
};
use super::{available, header, installed, migration_review};
use crate::shell::{Route, Shell};

/// The control the focus layer holds, as its id.
fn focused(view: &Entity<Shell>, cx: &mut VisualTestContext) -> Option<String> {
    view.read_with(cx, |shell, _| {
        shell
            .focus()
            .zones()
            .focused()
            .map(|id| id.as_str().to_owned())
    })
}

fn route(view: &Entity<Shell>, cx: &mut VisualTestContext) -> Route {
    view.read_with(cx, |shell, _| shell.route())
}

/// Presses the first row's Uninstall and checks the plan's confirmation opened on Cancel.
fn ask_to_uninstall(view: &Entity<Shell>, cx: &mut VisualTestContext) {
    focus(view, cx, installed::uninstall_id(0));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(depth(view, cx), 1, "the confirm is open");
    let on = focused(view, cx).expect("the confirm holds focus");
    assert!(on.ends_with(".cancel"), "it opens on Cancel: {on}");
}

/// The dialog is gone, nothing was removed, the tool is still listed and the page did not
/// navigate away.
fn assert_declined(view: &Entity<Shell>, cx: &mut VisualTestContext, backend: &Backend) {
    assert_eq!(depth(view, cx), 0, "the confirm closed");
    assert!(backend.removals.is_empty(), "nothing was removed");
    let page = screen(view, cx);
    let (pending, installs, banners) = page.read_with(cx, |s, _| {
        (
            s.vm.pending_uninstall().is_none(),
            s.vm.installs().len(),
            s.vm.banners().to_vec(),
        )
    });
    assert!(pending, "the view-model was answered no");
    assert_eq!(installs, 1);
    assert!(banners.is_empty(), "{banners:?}");
    assert_eq!(route(view, cx), Route::ProtonManager);
}

#[gpui::test]
fn escape_on_the_uninstall_confirm_closes_it_and_removes_nothing(cx: &mut TestAppContext) {
    let (view, cx, backend) = open_with(cx, with_tool());
    ask_to_uninstall(&view, cx);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_declined(&view, cx, &backend.borrow());
    // Focus returns to the page, and the next press asks again.
    ask_to_uninstall(&view, cx);
    assert_eq!(backend.borrow().plans, [TOOL, TOOL]);
}

#[gpui::test]
fn gamepad_b_on_the_uninstall_confirm_closes_it_and_removes_nothing(cx: &mut TestAppContext) {
    let (view, cx, backend) = open_with(cx, with_tool());
    ask_to_uninstall(&view, cx);
    // B closes the dialog even after Confirm armed: only an explicit Confirm removes.
    cx.executor()
        .advance_clock(crosshook_widgets::overlay::CONFIRM_ARM_DELAY);
    cx.run_until_parked();
    cx.dispatch_action(DismissOverlayBack);
    cx.run_until_parked();
    assert_declined(&view, cx, &backend.borrow());
    ask_to_uninstall(&view, cx);
    assert_eq!(backend.borrow().plans, [TOOL, TOOL]);
}

#[gpui::test]
fn gamepad_b_closes_the_migration_review_and_applies_nothing(cx: &mut TestAppContext) {
    let (view, cx, backend) = open_review(cx);
    assert_eq!(depth(&view, cx), 1, "the review is open");
    cx.dispatch_action(DismissOverlayBack);
    cx.run_until_parked();
    assert_eq!(depth(&view, cx), 0);
    let open = screen(&view, cx).read_with(cx, |s, _| s.vm.migration().is_open());
    assert!(!open, "the review state closed with the modal");
    assert!(backend.borrow().migrated.is_empty());
    assert_eq!(
        route(&view, cx),
        Route::ProtonManager,
        "B closed the modal, not the page"
    );
    assert_eq!(focused(&view, cx).as_deref(), Some(header::MIGRATION_ID));
}

#[gpui::test]
fn a_refused_uninstall_plan_shows_the_service_text_and_opens_no_confirm(cx: &mut TestAppContext) {
    let text = "Proton tool is outside the allowed install roots";
    let mut backend = with_tool();
    backend.refuse_plan = Some(ServiceError::new(
        ServiceErrorKind::Validation { field: "tool_path" },
        text,
    ));
    let (view, cx, backend) = open_with(cx, backend);
    focus(&view, cx, installed::uninstall_id(0));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(backend.borrow().plans, [TOOL]);
    assert_eq!(depth(&view, cx), 0, "no confirm without a plan");
    assert!(backend.borrow().removals.is_empty());
    let (banners, pending, installs) = screen(&view, cx).read_with(cx, |s, _| {
        (
            s.vm.banners().to_vec(),
            s.vm.pending_uninstall().is_none(),
            s.vm.installs().len(),
        )
    });
    assert_eq!(banners, [Banner::UninstallFailed(text.into())]);
    assert!(pending);
    assert_eq!(installs, 1, "the tool is still listed");
    // The row's button is usable again (a pending uninstall disables it).
    focus(&view, cx, installed::uninstall_id(0));
}

#[gpui::test]
fn a_failed_removal_shows_the_service_text_and_keeps_the_tool(cx: &mut TestAppContext) {
    let mut backend = with_tool();
    backend.refuse_uninstall = Some(ServiceError::new(ServiceErrorKind::Io, "uninstall failed"));
    let (view, cx, backend) = open_with(cx, backend);
    ask_to_uninstall(&view, cx);
    cx.executor()
        .advance_clock(crosshook_widgets::overlay::CONFIRM_ARM_DELAY);
    cx.run_until_parked();
    cx.simulate_keystrokes("tab enter");
    cx.run_until_parked();
    assert_eq!(
        backend.borrow().removals,
        [TOOL],
        "the removal was asked once"
    );
    assert_eq!(depth(&view, cx), 0);
    let (banners, installs, pending) = screen(&view, cx).read_with(cx, |s, _| {
        (
            s.vm.banners().to_vec(),
            s.vm.installs().len(),
            s.vm.pending_uninstall().is_none(),
        )
    });
    assert_eq!(
        banners,
        [Banner::UninstallFailed("uninstall failed".into())]
    );
    assert_eq!(installs, 1, "the tool is still listed");
    assert!(pending);
    focus(&view, cx, installed::uninstall_id(0));
}

#[gpui::test]
fn a_failed_row_apply_is_shown_in_the_review_and_the_row_stays(cx: &mut TestAppContext) {
    let text = "Replacement path no longer exists";
    let mut backend = Backend::default();
    backend.stale = vec![stale("alpha", 0.95)];
    backend.refuse_migration = Some(ServiceError::validation("new_path", text));
    let (view, cx, backend) = open_with(cx, backend);
    focus(&view, cx, header::MIGRATION_ID);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let apply = modal_id(&view, cx, &migration_review::row_suffix(0, "apply"));
    focus(&view, cx, apply.clone());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(backend.borrow().migrated.len(), 1);
    assert_eq!(depth(&view, cx), 1, "the review stays open");
    let (notice, rows) = screen(&view, cx).read_with(cx, |s, _| {
        let review = s.vm.migration();
        let rows = match review.phase() {
            ReviewPhase::Review(scan) => scan.suggestions.len(),
            other => panic!("not reviewing: {other:?}"),
        };
        (review.notice().cloned(), rows)
    });
    assert_eq!(notice, Some(ReviewNotice::Failed(text.into())));
    assert_eq!(rows, 1, "the row is still offered after the rescan");
    // Its Apply is usable again.
    focus(&view, cx, apply);
}

#[gpui::test]
fn tab_and_the_d_pad_walk_every_page_control(cx: &mut TestAppContext) {
    let (view, cx, _) = open_with(cx, with_tool());
    let expected = [
        header::MIGRATION_ID.to_owned(),
        header::ALL_PROVIDERS_ID.to_owned(),
        header::provider_id("ge-proton"),
        header::provider_id("proton-cachyos"),
        header::root_id(0),
        installed::uninstall_id(0),
        available::REFRESH_CATALOG_ID.to_owned(),
        available::LIST_ID.to_owned(),
    ];

    // Tab visits every control once, in page order, and wraps.
    focus(&view, cx, expected[0].clone());
    let mut walk = vec![focused(&view, cx).expect("focused")];
    for _ in 0..expected.len() {
        cx.simulate_keystrokes("tab");
        cx.run_until_parked();
        walk.push(focused(&view, cx).expect("focused"));
    }
    let page: Vec<&String> = walk
        .iter()
        .filter(|id| id.starts_with(super::FOCUS_PREFIX))
        .collect();
    for control in &expected {
        assert!(walk.contains(control), "{control} not reached: {walk:?}");
    }
    let order: Vec<usize> = expected
        .iter()
        .map(|control| page.iter().position(|id| *id == control).unwrap())
        .collect();
    assert!(
        order.windows(2).all(|pair| pair[0] < pair[1]),
        "Tab follows the page: {walk:?}"
    );
    // Shift+Tab walks back.
    focus(&view, cx, available::REFRESH_CATALOG_ID);
    cx.simulate_keystrokes("shift-tab");
    cx.run_until_parked();
    assert_eq!(
        focused(&view, cx),
        Some(installed::uninstall_id(0)),
        "Shift+Tab goes to the previous control"
    );

    // The D-pad (the arrows) moves through the page by geometry: across the provider chips,
    // down the header, and down the right-hand actions to the list.
    for (from, key, to) in [
        (
            header::ALL_PROVIDERS_ID.to_owned(),
            "up",
            header::MIGRATION_ID.to_owned(),
        ),
        (
            header::ALL_PROVIDERS_ID.to_owned(),
            "right",
            header::provider_id("ge-proton"),
        ),
        (
            header::provider_id("ge-proton"),
            "right",
            header::provider_id("proton-cachyos"),
        ),
        (
            header::provider_id("proton-cachyos"),
            "left",
            header::provider_id("ge-proton"),
        ),
        (
            header::ALL_PROVIDERS_ID.to_owned(),
            "down",
            header::root_id(0),
        ),
        (
            installed::uninstall_id(0),
            "down",
            available::REFRESH_CATALOG_ID.to_owned(),
        ),
        (
            available::REFRESH_CATALOG_ID.to_owned(),
            "down",
            available::LIST_ID.to_owned(),
        ),
        (
            available::REFRESH_CATALOG_ID.to_owned(),
            "up",
            installed::uninstall_id(0),
        ),
    ] {
        focus(&view, cx, from.clone());
        cx.simulate_keystrokes(key);
        cx.run_until_parked();
        assert_eq!(focused(&view, cx), Some(to), "{key} from {from}");
    }

    // RB (F6) leaves the page's zone and LB (Shift+F6) comes back to the same control.
    focus(&view, cx, installed::uninstall_id(0));
    cx.simulate_keystrokes("f6");
    cx.run_until_parked();
    let away = focused(&view, cx);
    assert!(
        away.as_deref()
            .is_some_and(|id| !id.starts_with(super::FOCUS_PREFIX)),
        "F6 moves to another zone: {away:?}"
    );
    cx.simulate_keystrokes("shift-f6");
    cx.run_until_parked();
    assert_eq!(focused(&view, cx), Some(installed::uninstall_id(0)));
}
