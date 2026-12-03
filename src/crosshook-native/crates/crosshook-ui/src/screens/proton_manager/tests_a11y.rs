//! Proton Manager accessible names (YAN-905): every focusable control on the page, in the
//! uninstall confirmation and in the migration review carries the name a screen reader reads.

use crosshook_widgets::a11y::snapshot;
use gpui::{accesskit::Role, Entity, TestAppContext, VisualTestContext};

use crate::screens::a11y_names::{assert_all_named, named, recorded as names};

use super::tests::{depth, focus, modal_id, open_with, stale, with_tool};
use super::{available, header, installed, migration_review, status, FOCUS_PREFIX};
use crate::shell::Shell;

fn focused(view: &Entity<Shell>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |shell, _| {
        shell
            .focus()
            .zones()
            .focused()
            .map(|id| id.as_str().to_owned())
    })
    .expect("a control holds focus")
}

#[gpui::test]
fn every_page_control_has_a_meaningful_accessible_name(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(snapshot::Recorder::default()));
    let mut backend = with_tool();
    backend.stale = vec![stale("alpha", 0.95), stale("gamma", 0.5)];
    let (view, cx, _) = open_with(cx, backend);
    // An install in flight draws its progress card's Cancel.
    focus(&view, cx, available::LIST_ID);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    let page = names(cx);
    for (key, role, name) in [
        (
            header::MIGRATION_ID,
            Role::Button,
            "Fix profile Proton paths…",
        ),
        (header::ALL_PROVIDERS_ID, Role::Button, "All providers"),
        (&header::provider_id("ge-proton"), Role::Button, "GE-Proton"),
        (
            &header::provider_id("proton-cachyos"),
            Role::Button,
            "Proton-CachyOS",
        ),
        (&installed::uninstall_id(0), Role::Button, "Uninstall"),
        (
            available::REFRESH_CATALOG_ID,
            Role::Button,
            "Refresh catalog",
        ),
        (available::LIST_ID, Role::List, "Available Proton versions"),
        (
            &status::op_button_id("op-1", "cancel"),
            Role::Button,
            "Cancel",
        ),
    ] {
        assert_eq!(named(&page, key), (role, name.to_owned()), "{key}");
    }
    let (role, root) = named(&page, &header::root_id(0));
    assert_eq!(role, Role::Button);
    assert!(
        root.contains("install root ~/.steam/root/compatibilitytools.d")
            && root.contains("writable"),
        "the root chip names its path and state: {root}"
    );
    assert!(assert_all_named(&page, FOCUS_PREFIX) >= 9);

    // The uninstall confirmation: Cancel and the destructive action, by name.
    focus(&view, cx, installed::uninstall_id(0));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(depth(&view, cx), 1);
    let cancel = focused(&view, cx);
    let dialog = cancel.trim_end_matches("cancel").to_owned();
    let confirm = names(cx);
    assert_eq!(named(&confirm, &cancel), (Role::Button, "Cancel".into()));
    assert_eq!(
        named(&confirm, &format!("{dialog}confirm")),
        (
            Role::Button,
            super::uninstall_confirm::CONFIRM_LABEL.to_owned()
        )
    );
    assert!(assert_all_named(&confirm, &dialog) >= 2);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(depth(&view, cx), 0);

    // The migration review: the checkboxes name their profile and field, the buttons their
    // action, and the collapsed group its count.
    focus(&view, cx, header::MIGRATION_ID);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let id = |cx: &mut VisualTestContext, suffix: &str| modal_id(&view, cx, suffix);
    let modal = names(cx);
    let expected = [
        (
            id(cx, migration_review::SELECT_ALL),
            Role::CheckBox,
            "Select all safe migration suggestions",
        ),
        (
            id(cx, &migration_review::row_suffix(0, "select")),
            Role::CheckBox,
            "Select alpha (Steam Proton) for migration",
        ),
        (
            id(cx, &migration_review::row_suffix(0, "apply")),
            Role::Button,
            "Apply",
        ),
        (
            id(cx, migration_review::APPLY_SELECTED),
            Role::Button,
            "Apply selected (1)",
        ),
        (id(cx, migration_review::RESCAN), Role::Button, "Rescan"),
        (id(cx, migration_review::CLOSE), Role::Button, "Close"),
    ];
    for (key, role, name) in &expected {
        assert_eq!(named(&modal, key), (*role, (*name).to_owned()), "{key}");
    }
    let group = id(cx, migration_review::MANUAL_REVIEW);
    assert_eq!(named(&modal, &group).1, "Needs Manual Review (1)");
    let scope = id(cx, "");
    assert!(assert_all_named(&modal, &scope) > expected.len());
    // Opened, the group's rows are named too.
    focus(&view, cx, group);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let opened = names(cx);
    assert_eq!(
        named(&opened, &id(cx, &migration_review::row_suffix(1, "select"))),
        (
            Role::CheckBox,
            "Select gamma (Steam Proton) for migration".into()
        )
    );
    assert!(assert_all_named(&opened, &scope) >= expected.len() + 3);
}
