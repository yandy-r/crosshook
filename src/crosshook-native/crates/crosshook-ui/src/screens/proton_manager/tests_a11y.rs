//! Proton Manager accessible names (YAN-905): every focusable control on the page, in the
//! uninstall confirmation and in the migration review carries the name a screen reader reads.

use crosshook_view_model::proton_manager::{InstallRoot, ProtonManagerIntent, RootKind};
use gpui::{accesskit::Role, Entity, TestAppContext, VisualTestContext};

use crate::a11y_support::record;
use crate::screens::a11y_names::{assert_all_named, audit, named, recorded as names};

use super::tests::{depth, focus, modal_id, open_with, screen, stale, with_tool, Backend};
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
    cx.update(record);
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

/// The names of the available list's rows in a fresh frame: the recorded
/// `proton-manager.available.item.N` list items.
fn row_names(cx: &mut VisualTestContext) -> Vec<String> {
    let prefix = format!("{}.item.", available::LIST_ID);
    names(cx)
        .into_iter()
        .filter(|(key, role, _)| key.starts_with(&prefix) && *role == Role::ListItem)
        .map(|(_, _, name)| name)
        .collect()
}

/// Classic: routes.a11y.test.tsx › ProtonManagerPage accessibility › has no axe violations,
/// and modals: the uninstall confirmation and the migration review are named modal dialogs
/// that keep Tab inside.
#[gpui::test]
fn the_page_and_its_dialogs_have_no_accessibility_violations(cx: &mut TestAppContext) {
    cx.update(record);
    let mut backend = with_tool();
    backend.stale = vec![stale("alpha", 0.95)];
    let (view, cx, _) = open_with(cx, backend);

    let report = audit(cx, Some(FOCUS_PREFIX));
    report.assert_clean();
    assert!(report.interactive >= 8, "{} controls", report.interactive);

    focus(&view, cx, installed::uninstall_id(0));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(depth(&view, cx), 1);
    let report = audit(cx, Some("overlay."));
    report.assert_clean();
    assert!(report.dialogs >= 1, "the confirmation is a dialog");
    let dialog = focused(&view, cx).trim_end_matches("cancel").to_owned();
    for key in ["tab", "tab", "tab", "shift-tab", "shift-tab", "tab"] {
        cx.simulate_keystrokes(key);
        cx.run_until_parked();
        let now = focused(&view, cx);
        assert!(
            now.starts_with(&dialog),
            "focus left the dialog after {key}: {now}"
        );
    }
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(depth(&view, cx), 0);

    focus(&view, cx, header::MIGRATION_ID);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(depth(&view, cx), 1);
    let report = audit(cx, Some("overlay."));
    report.assert_clean();
    assert!(report.dialogs >= 1, "the review is a dialog");
    let review = modal_id(&view, cx, "");
    for key in ["tab", "tab", "tab", "shift-tab", "tab", "tab"] {
        cx.simulate_keystrokes(key);
        cx.run_until_parked();
        let now = focused(&view, cx);
        assert!(
            now.starts_with(&review),
            "focus left the review after {key}: {now}"
        );
    }
}

/// Classic: components.a11y.test.tsx › VersionRow accessibility › install button names the
/// version: an available row's name carries its version tag and the Install action.
#[gpui::test]
fn an_available_row_names_its_version_and_its_install_action(cx: &mut TestAppContext) {
    cx.update(record);
    let (_view, cx, _) = open_with(cx, Backend::default());
    let page = names(cx);
    let (role, name) = named(&page, "proton-manager.available.item.0.install");
    assert_eq!(role, Role::Button);
    assert!(name.starts_with("Install "), "{name}");
    let rows = row_names(cx);
    assert!(rows.len() > 5, "{rows:?}");
    for row in &rows {
        let tag = row.split(", ").next().unwrap_or_default();
        assert!(
            tag.starts_with("ge-proton-") || tag.starts_with("proton-cachyos-"),
            "the row names its version: {row}"
        );
        assert!(row.contains(", Install"), "{row}");
        assert!(!row.contains("unavailable"), "installing works here: {row}");
    }
}

/// Classic: components.a11y.test.tsx › VersionRow accessibility › install button names the
/// version (Classic's disabled button carries the title "No writable install root available"):
/// with no writable root the row says it is unavailable and the page says why.
#[gpui::test]
fn without_a_writable_root_the_row_says_installing_is_unavailable(cx: &mut TestAppContext) {
    cx.update(record);
    let backend = Backend {
        roots: Some(vec![InstallRoot {
            kind: RootKind::NativeSteam,
            path: "/home/u/.steam/root/compatibilitytools.d".into(),
            display: "~/.steam/root/compatibilitytools.d".into(),
            writable: false,
        }]),
        ..Backend::default()
    };
    let (view, cx, _) = open_with(cx, backend);
    let page = names(cx);
    let (role, name) = named(&page, "proton-manager.no-writable-root");
    assert_eq!(role, Role::Alert);
    assert!(
        name.starts_with("No writable compatibilitytools.d found."),
        "{name}"
    );
    assert_eq!(
        named(&page, "proton-manager.install-disabled"),
        (
            Role::Status,
            "Install actions are disabled (see the notice above).".to_owned(),
        ),
    );
    let (tree, keys) = crate::a11y_support::fresh_tree(cx);
    let install =
        crate::a11y_support::node(&tree, &keys, "proton-manager.available.item.0.install")
            .expect("install button in the recorded tree");
    assert!(install.is_disabled());
    assert!(!install.supports_action(gpui::accesskit::Action::Click));
    let rows = row_names(cx);
    assert!(rows.len() > 5, "{rows:?}");
    for row in &rows {
        assert!(row.contains(", Install"), "{row}");
        assert!(row.ends_with("Install (unavailable)"), "{row}");
        assert!(
            row.starts_with("ge-proton-") || row.starts_with("proton-cachyos-"),
            "the row still names its version: {row}"
        );
    }
    screen(&view, cx).read_with(cx, |page, _| {
        assert!(!page.vm.has_writable_root(), "no root can be written");
        assert!(!page.vm.can_install(), "so installs are off");
    });
}

#[gpui::test]
fn a_selected_root_becoming_read_only_exposes_a_named_alert(cx: &mut TestAppContext) {
    cx.update(record);
    let (view, cx, _) = open_with(cx, Backend::default());
    let page = screen(&view, cx);
    page.update(cx, |page, cx| {
        let mut selected = page.vm.effective_root().expect("writable root").clone();
        page.send(ProtonManagerIntent::SelectRoot(selected.path.clone()), cx);
        selected.writable = false;
        let alternative = InstallRoot {
            kind: RootKind::NativeSteam,
            path: "/writable/compatibilitytools.d".into(),
            display: "/writable/compatibilitytools.d".into(),
            writable: true,
        };
        page.send(
            ProtonManagerIntent::RootsLoaded(Ok(vec![selected, alternative])),
            cx,
        );
    });
    let page = names(cx);
    let (role, name) = named(&page, "proton-manager.read-only-root");
    assert_eq!(role, Role::Alert);
    assert!(
        name.starts_with("The selected install root is read-only."),
        "{name}"
    );
}
