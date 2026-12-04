//! The review stage's accessibility tree: per-tool button names and the Install help's expanded
//! state, the required-field list, and the required rows' jump to the field they name.

use accesskit_consumer::Tree;
use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::onboarding::OnboardingStage;
use crosshook_view_model::profile::editor::ProfileField;
use crosshook_widgets::a11y::snapshot;
use gpui::{accesskit, TestAppContext, VisualTestContext};

use super::support::{native, rig, snapshot_with_tool, stage, Rig};
use crate::screens::a11y_names::{assert_all_named, audit, recorded};
use crate::screens::profiles::editor::field_focus_id;

/// What a screen reader would find: each node's role, name and expanded state, in tree order.
fn spoken(rig: &Rig, cx: &mut TestAppContext) -> Vec<(accesskit::Role, String, Option<bool>)> {
    rig.window(cx, |_, window, cx| {
        snapshot::clear(cx);
        window.refresh();
    });
    rig.sim.render(cx);
    let (update, _) = cx.update(|app| snapshot::tree(app));
    let tree = Tree::new(update, true);
    let state = tree.state();
    state
        .root()
        .children()
        .map(|node| {
            (
                node.role(),
                node.label().unwrap_or_default(),
                node.data().is_expanded(),
            )
        })
        .collect()
}

fn find(
    nodes: &[(accesskit::Role, String, Option<bool>)],
    name: &str,
) -> Option<(accesskit::Role, Option<bool>)> {
    nodes
        .iter()
        .find(|(_, label, _)| label == name)
        .map(|(role, _, expanded)| (*role, *expanded))
}

#[gpui::test]
fn each_tool_button_names_its_tool_and_the_toggle_says_whether_it_is_expanded(
    cx: &mut TestAppContext,
) {
    cx.update(|cx| cx.set_global(snapshot::Recorder::default()));
    let rig = rig(cx, false, |port, _| {
        *port.immediate.borrow_mut() = Some(Ok(snapshot_with_tool("sudo pacman -S gamescope")));
    });
    rig.open(cx, None);
    native(&rig, cx);
    rig.to_review(cx);

    let closed = spoken(&rig, cx);
    assert_eq!(
        find(&closed, "Install help for Gamescope"),
        Some((accesskit::Role::Button, Some(false))),
        "{closed:?}"
    );
    assert_eq!(find(&closed, "Copy command for Gamescope"), None);

    rig.press(cx, "tool.0.help");
    let open = spoken(&rig, cx);
    assert_eq!(
        find(&open, "Hide install help for Gamescope"),
        Some((accesskit::Role::Button, Some(true))),
        "{open:?}"
    );
    assert_eq!(find(&open, "Install help for Gamescope"), None);
    assert!(
        find(&open, "Copy command for Gamescope").is_some(),
        "{open:?}"
    );
    assert!(find(&open, "Open docs for Gamescope").is_some(), "{open:?}");
}

#[gpui::test]
fn the_required_rows_are_one_named_list(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(snapshot::Recorder::default()));
    let rig = rig(cx, false, |_, _| {});
    rig.open(cx, None);
    native(&rig, cx);
    rig.to_review(cx);
    let nodes = spoken(&rig, cx);
    assert_eq!(
        find(&nodes, "Required fields"),
        Some((accesskit::Role::List, None)),
        "{nodes:?}"
    );
    assert!(find(&nodes, "Profile name: Missing").is_some());
    assert!(find(&nodes, "Runner method: Ready").is_some());
}

#[gpui::test]
fn activating_a_missing_row_goes_to_its_stage_and_focuses_the_field(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |_, _| {});
    rig.open(cx, None);
    rig.to_review(cx);
    assert_eq!(stage(&rig, cx), OnboardingStage::Review);

    rig.press(cx, "field.runtime-prefix-path");
    for _ in 0..3 {
        rig.sim.render(cx);
    }
    assert_eq!(stage(&rig, cx), OnboardingStage::Runtime);
    let wanted = field_focus_id(ProfileField::RuntimePrefixPath);
    assert_eq!(rig.focused(cx).as_deref(), Some(wanted.as_str()));

    rig.press(cx, "next");
    rig.press(cx, "next");
    rig.press(cx, "next");
    assert_eq!(stage(&rig, cx), OnboardingStage::Review);
    rig.press(cx, "field.profile-name");
    for _ in 0..3 {
        rig.sim.render(cx);
    }
    assert_eq!(stage(&rig, cx), OnboardingStage::IdentityGame);
    let wanted = field_focus_id(ProfileField::ProfileName);
    assert_eq!(rig.focused(cx).as_deref(), Some(wanted.as_str()));
}

#[gpui::test]
fn a_ready_row_does_not_move_the_wizard(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |_, _| {});
    rig.open(cx, None);
    native(&rig, cx);
    rig.fill(cx, ProfileField::ProfileName, "Game");
    rig.to_review(cx);
    rig.press(cx, "field.profile-name");
    for _ in 0..3 {
        rig.sim.render(cx);
    }
    assert_eq!(stage(&rig, cx), OnboardingStage::Review);
    assert_eq!(
        rig.read(cx, super::super::OnboardingWizardView::method),
        LaunchMethod::Native
    );
}

/// Classic: modals.a11y.test.tsx › OnboardingWizard accessibility › has no axe violations when
/// open on the identity_game stage. The wizard is one named modal dialog (Classic names it by its
/// stage heading, the native dialog by its title "Setup wizard") and every field and button in
/// it has a role and a name.
#[gpui::test]
fn the_identity_game_stage_is_a_named_modal_dialog_with_every_control_named(
    cx: &mut TestAppContext,
) {
    cx.update(|cx| cx.set_global(snapshot::Recorder::default()));
    let rig = rig(cx, false, |_, _| {});
    rig.open(cx, None);
    assert_eq!(stage(&rig, cx), OnboardingStage::IdentityGame);

    let mut vcx = VisualTestContext::from_window(rig.sim.window(), cx);
    let report = audit(&mut vcx, None);
    report.assert_clean();
    assert_eq!(report.dialogs, 1, "the wizard is the one dialog");
    assert!(report.interactive >= 4, "{} controls", report.interactive);

    let nodes = recorded(&mut vcx);
    let dialogs: Vec<_> = nodes
        .iter()
        .filter(|(_, role, _)| *role == accesskit::Role::Dialog)
        .collect();
    assert_eq!(dialogs.len(), 1, "{dialogs:?}");
    assert_eq!(dialogs[0].2, super::super::MODAL_LABEL);
    assert!(assert_all_named(&nodes, "overlay.") >= 3);
    assert!(assert_all_named(&nodes, "profile-editor.") >= 1);
    for key in ["overlay.", "profile-editor."] {
        assert!(
            nodes
                .iter()
                .filter(|(k, _, _)| k.starts_with(key))
                .all(|(_, role, _)| *role != accesskit::Role::Unknown),
            "{key} has an Unknown role"
        );
    }
}
