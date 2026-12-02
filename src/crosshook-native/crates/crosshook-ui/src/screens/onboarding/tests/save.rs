//! The review stage's required fields and the save flow.

use crosshook_view_model::onboarding::{duplicate_name_message, OnboardingStage};
use crosshook_view_model::profile::editor::ProfileField;
use gpui::TestAppContext;

use super::support::{failure, rig, snapshot, stage};

#[gpui::test]
fn save_is_disabled_until_every_required_field_is_filled(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |port, _| {
        *port.immediate.borrow_mut() = Some(Ok(snapshot("10:00")));
    });
    rig.open(cx, None);
    rig.to_review(cx);
    assert_eq!(stage(&rig, cx), OnboardingStage::Review);
    for field in [
        "profile-name",
        "game-name",
        "game-executable-path",
        "runner-method",
        "runtime-prefix-path",
        "runtime-proton-path",
    ] {
        let row = rig.id(cx, &format!("field.{field}"));
        assert!(
            rig.focus(cx, &row),
            "the {field} row is reachable by keyboard"
        );
    }
    let save = rig.id(cx, "save");
    assert!(
        !rig.focus(cx, &save),
        "Save is disabled while fields are missing"
    );
    rig.fill(cx, ProfileField::ProfileName, "Game");
    rig.fill(cx, ProfileField::GameName, "Game");
    rig.fill(cx, ProfileField::ExecutablePath, "/games/game.exe");
    rig.fill(cx, ProfileField::RuntimePrefixPath, "/prefix");
    rig.fill(cx, ProfileField::RuntimeProtonPath, "/proton");
    assert!(rig.focus(cx, &save), "Save is enabled once they are");
}

#[gpui::test]
fn a_successful_save_dismisses_once_then_closes_with_the_name(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |port, _| {
        *port.immediate.borrow_mut() = Some(Ok(snapshot("10:00")));
    });
    rig.open(cx, None);
    rig.fill_native(cx);
    rig.to_review(cx);
    rig.press(cx, "save");
    assert_eq!(*rig.editor.saves.borrow(), ["My Game"]);
    assert_eq!(rig.port.dismisses.get(), 1, "onboarding is dismissed once");
    assert_eq!(*rig.closed.borrow(), [Some("My Game".to_owned())]);
    assert_eq!(rig.depth(cx), 0, "the modal closed");
    assert!(!rig.read(cx, |wizard, _| wizard.is_open()));
}

#[gpui::test]
fn a_failed_save_keeps_the_wizard_open_with_the_banner_and_can_retry(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |port, editor| {
        *port.immediate.borrow_mut() = Some(Ok(snapshot("10:00")));
        *editor.fail_save.borrow_mut() = Some(failure("disk full"));
    });
    rig.open(cx, None);
    rig.fill_native(cx);
    rig.to_review(cx);
    rig.press(cx, "save");
    assert!(rig.editor.saves.borrow().is_empty());
    assert_eq!(rig.port.dismisses.get(), 0);
    assert!(rig.closed.borrow().is_empty());
    assert_eq!(rig.depth(cx), 1, "the modal stays open");
    let banner = rig.vm(cx, |vm| vm.banner().map(str::to_owned));
    assert!(
        banner
            .as_deref()
            .is_some_and(|text| text.contains("disk full")),
        "{banner:?}"
    );
    assert!(rig.drawn(cx, "onboarding.banner"));

    rig.editor.fail_save.borrow_mut().take();
    rig.press(cx, "save");
    assert_eq!(
        *rig.closed.borrow(),
        [Some("My Game".to_owned())],
        "Save works again"
    );
}

#[gpui::test]
fn a_duplicate_name_is_refused_until_it_is_edited(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |port, editor| {
        *port.immediate.borrow_mut() = Some(Ok(snapshot("10:00")));
        editor.names.borrow_mut().push("My Game".to_owned());
    });
    rig.open(cx, None);
    rig.fill_native(cx);
    rig.to_review(cx);
    rig.press(cx, "save");
    assert_eq!(
        rig.vm(cx, |vm| vm.banner().map(str::to_owned)),
        Some(duplicate_name_message("My Game"))
    );
    assert!(rig.editor.saves.borrow().is_empty(), "nothing was written");
    assert!(rig.closed.borrow().is_empty());
    rig.fill(cx, ProfileField::ProfileName, "My Game 2");
    assert_eq!(
        rig.vm(cx, |vm| vm.banner().map(str::to_owned)),
        None,
        "editing the name clears it"
    );
}
