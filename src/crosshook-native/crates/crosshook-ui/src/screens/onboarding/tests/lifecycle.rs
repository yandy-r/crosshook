//! The wizard's lifecycle and the editor inside it: a failed new-profile load, the editor's
//! signals and focus requests on every stage, the modal closing under the wizard, reopening,
//! and a real Select driven by keyboard.

use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::onboarding::{OnboardingIntent, OnboardingStage, OnboardingWizard};
use crosshook_view_model::profile::editor::ProfileField;
use gpui::TestAppContext;

use super::support::{failure, native, rig, snapshot, stage};
use crate::screens::onboarding::OnboardingWizardView;
use crate::screens::profiles::editor::field_focus_id;

#[gpui::test]
fn a_failed_new_profile_load_shows_the_message_and_can_retry_or_skip(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |_, editor| {
        *editor.fail_create.borrow_mut() = Some(failure("could not create the profile"));
    });
    rig.open(cx, None);
    assert!(rig.drawn(cx, "onboarding.load-failed"), "the message shows");
    assert!(!rig.drawn(cx, "profile-editor.stage") || rig.drawn(cx, "onboarding.load-failed"));
    for suffix in ["skip", "retry-load"] {
        let id = rig.id(cx, suffix);
        assert!(rig.focus(cx, &id), "{suffix} is usable after a failed load");
    }

    rig.editor.fail_create.borrow_mut().take();
    rig.press(cx, "retry-load");
    assert!(!rig.drawn(cx, "onboarding.load-failed"));
    assert!(rig.drawn(cx, "profile-editor.stage"), "the form is back");
    rig.fill(cx, ProfileField::GameName, "Game");
    assert_eq!(rig.text(cx, ProfileField::GameName), "Game");
}

#[gpui::test]
fn skip_setup_still_works_after_a_failed_load(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |_, editor| {
        *editor.fail_create.borrow_mut() = Some(failure("could not create the profile"));
    });
    rig.open(cx, None);
    rig.press(cx, "skip");
    assert_eq!(*rig.closed.borrow(), [None]);
    assert_eq!(rig.port.dismisses.get(), 1);
    assert_eq!(rig.depth(cx), 0);
}

#[gpui::test]
fn a_save_the_editor_refuses_reports_once_and_the_editors_focus_request_moves_to_its_stage(
    cx: &mut TestAppContext,
) {
    let rig = rig(cx, false, |port, _| {
        *port.immediate.borrow_mut() = Some(Ok(snapshot("10:00")));
    });
    rig.open(cx, None);
    native(&rig, cx);
    rig.fill(cx, ProfileField::ProfileName, "Game");
    rig.fill(cx, ProfileField::GameName, "Game");
    rig.to_review(cx);
    assert_eq!(stage(&rig, cx), OnboardingStage::Review);

    // Save with no executable path: the wizard's check is bypassed, so the editor's own
    // validation refuses (it never starts a write) and the wizard must still hear back.
    let wizard = rig.wizard(cx);
    wizard.update(cx, |wizard, wcx| {
        wizard.send(
            OnboardingIntent::Save {
                name: "Game".to_owned(),
                existing_names: Vec::new(),
                ready: true,
            },
            wcx,
        );
    });
    for _ in 0..4 {
        rig.sim.render(cx);
    }
    assert!(rig.editor.saves.borrow().is_empty(), "nothing was written");
    assert!(
        !rig.vm(cx, OnboardingWizard::is_saving),
        "the save was reported finished"
    );
    assert!(!rig.read(cx, |wizard, _| wizard.save_pending));
    assert!(
        rig.vm(cx, |vm| vm
            .banner()
            .is_some_and(|text| text.contains("executable"))),
        "the editor's message is the banner"
    );
    // The editor asked to focus the field: Review has none, so the wizard went to its stage.
    assert_eq!(stage(&rig, cx), OnboardingStage::IdentityGame);
    let wanted = field_focus_id(ProfileField::ExecutablePath);
    assert_eq!(rig.focused(cx).as_deref(), Some(wanted.as_str()));

    rig.fill(cx, ProfileField::ExecutablePath, "/games/game.sh");
    rig.to_review(cx);
    rig.press(cx, "save");
    assert_eq!(
        *rig.closed.borrow(),
        [Some("Game".to_owned())],
        "Save works after"
    );
}

#[gpui::test]
fn closing_the_modal_behind_the_wizards_back_resets_it_and_tells_the_opener_once(
    cx: &mut TestAppContext,
) {
    let rig = rig(cx, false, |_, _| {});
    rig.open(cx, None);
    rig.press(cx, "next");
    rig.fill(cx, ProfileField::GameName, "Left over");
    let modal = rig.read(cx, |wizard, _| wizard.modal).expect("open");
    rig.window(cx, |h, _, cx| h.overlays.close(modal, cx));
    rig.sim.render(cx);

    assert_eq!(rig.depth(cx), 0);
    assert_eq!(*rig.closed.borrow(), [None], "the opener heard once");
    assert!(!rig.read(cx, |wizard, _| wizard.is_open()));
    assert!(
        !rig.vm(cx, OnboardingWizard::is_open),
        "the view-model is reset"
    );
    assert_eq!(rig.port.dismisses.get(), 0, "onboarding is not dismissed");

    rig.open(cx, None);
    assert_eq!(rig.depth(cx), 1);
    assert_eq!(stage(&rig, cx), OnboardingStage::IdentityGame);
    assert_eq!(rig.text(cx, ProfileField::GameName), "", "blank again");
    assert_eq!(rig.port.probes.get(), 2);
    rig.sim.tap_key(cx, "escape");
    assert_eq!(
        *rig.closed.borrow(),
        [None, None],
        "each close reported once"
    );
}

#[gpui::test]
fn closing_through_the_wizard_reports_once_even_though_the_modal_hook_runs(
    cx: &mut TestAppContext,
) {
    let rig = rig(cx, false, |_, _| {});
    rig.open(cx, None);
    rig.press(cx, "skip");
    rig.sim.render(cx);
    assert_eq!(*rig.closed.borrow(), [None]);
    assert_eq!(rig.port.dismisses.get(), 1);
}

#[gpui::test]
fn reopening_after_a_saved_profile_starts_blank(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |port, _| {
        *port.immediate.borrow_mut() = Some(Ok(snapshot("10:00")));
    });
    rig.open(cx, None);
    rig.fill_native(cx);
    rig.to_review(cx);
    rig.press(cx, "save");
    assert_eq!(*rig.closed.borrow(), [Some("My Game".to_owned())]);

    rig.open(cx, None);
    assert_eq!(rig.depth(cx), 1);
    assert_eq!(stage(&rig, cx), OnboardingStage::IdentityGame);
    for field in [
        ProfileField::ProfileName,
        ProfileField::GameName,
        ProfileField::ExecutablePath,
    ] {
        assert_eq!(rig.text(cx, field), "", "{field:?} starts blank");
    }
    assert!(rig.read(cx, |wizard, app| wizard.model(app).saved_name().is_none()));
    assert!(!rig.vm(cx, OnboardingWizard::is_busy));
    rig.sim.tap_key(cx, "escape");
    assert_eq!(rig.closed.borrow().len(), 2);
}

#[gpui::test]
fn the_runner_select_works_by_keyboard_inside_the_modal(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |_, _| {});
    rig.open(cx, None);
    rig.press(cx, "next");
    assert_eq!(stage(&rig, cx), OnboardingStage::Runtime);
    let method =
        |rig: &super::support::Rig, cx: &TestAppContext| rig.read(cx, OnboardingWizardView::method);
    assert_eq!(method(&rig, cx), LaunchMethod::ProtonRun);

    let select = field_focus_id(ProfileField::LaunchMethod);
    assert!(
        rig.focus(cx, &select),
        "the Select is reachable in the modal"
    );
    for key in ["enter", "down", "enter"] {
        rig.sim.tap_key(cx, key);
    }
    assert_eq!(
        method(&rig, cx),
        LaunchMethod::Native,
        "Down, Enter chose Native"
    );
    assert_eq!(rig.depth(cx), 1, "the Select's list closed with the choice");
    assert_eq!(
        rig.read(cx, |wizard, app| wizard.vm.eyebrow(wizard.method(app))),
        "Step 2 of 4"
    );
}
