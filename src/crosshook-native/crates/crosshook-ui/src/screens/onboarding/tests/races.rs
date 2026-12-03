//! The wizard against things that happen out of order: profile names that changed between
//! openings, a modal closed or dismissed while a save or a dismissal runs, a probe answered
//! after a reopen, and a banner that outlives the draft it was about.

use std::time::Duration;

use crosshook_view_model::onboarding::{duplicate_name_message, OnboardingStage, OnboardingWizard};
use crosshook_view_model::profile::editor::ProfileField;
use gpui::TestAppContext;

use super::support::{failure, native, rig, snapshot, stage, Rig};
use crate::screens::onboarding::OnboardingWizardView;

fn banner(rig: &Rig, cx: &TestAppContext) -> Option<String> {
    rig.vm(cx, |vm| vm.banner().map(str::to_owned))
}

/// Fills a native profile, goes to Review and presses Save.
fn save_my_game(rig: &Rig, cx: &mut TestAppContext) {
    rig.fill_native(cx);
    rig.to_review(cx);
    rig.press(cx, "save");
}

#[gpui::test]
fn a_name_saved_by_an_earlier_run_is_refused_when_the_wizard_opens_again(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |port, _| {
        *port.immediate.borrow_mut() = Some(Ok(snapshot("10:00")));
    });
    rig.open(cx, None);
    save_my_game(&rig, cx);
    assert_eq!(*rig.closed.borrow(), [Some("My Game".to_owned())]);
    assert_eq!(*rig.editor.saves.borrow(), ["My Game"]);

    let loads = rig.editor.context_loads.get();
    rig.open(cx, None);
    assert!(
        rig.editor.context_loads.get() > loads,
        "opening reads the profile names again"
    );
    save_my_game(&rig, cx);
    assert_eq!(
        banner(&rig, cx),
        Some(duplicate_name_message("My Game")),
        "the name the first run saved is a duplicate now"
    );
    assert_eq!(
        *rig.editor.saves.borrow(),
        ["My Game"],
        "the second save never reached the writer"
    );
    assert_eq!(rig.closed.borrow().len(), 1);
    assert_eq!(rig.depth(cx), 1, "the wizard stays open");
}

#[gpui::test]
fn a_name_that_appeared_after_the_names_were_read_is_refused_by_the_writer(
    cx: &mut TestAppContext,
) {
    let rig = rig(cx, false, |port, _| {
        *port.immediate.borrow_mut() = Some(Ok(snapshot("10:00")));
    });
    rig.open(cx, None);
    rig.fill_native(cx);
    rig.to_review(cx);
    // Written elsewhere after the wizard read its names: the wizard's own guard cannot know.
    rig.editor.names.borrow_mut().push("My Game".to_owned());
    rig.press(cx, "save");
    for _ in 0..3 {
        rig.sim.render(cx);
    }
    assert!(rig.editor.saves.borrow().is_empty(), "nothing was replaced");
    assert!(rig.closed.borrow().is_empty());
    assert_eq!(rig.depth(cx), 1);
    assert!(
        banner(&rig, cx).is_some_and(|text| text.contains("already exists")),
        "{:?}",
        banner(&rig, cx)
    );
    assert_eq!(
        stage(&rig, cx),
        OnboardingStage::IdentityGame,
        "the name field is shown"
    );
}

#[gpui::test]
fn escape_and_skip_do_nothing_while_a_save_runs(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |port, editor| {
        *port.immediate.borrow_mut() = Some(Ok(snapshot("10:00")));
        editor.hold_save.set(true);
    });
    rig.open(cx, None);
    save_my_game(&rig, cx);
    assert!(rig.vm(cx, OnboardingWizard::is_saving));

    rig.sim.tap_key(cx, "escape");
    assert_eq!(
        stage(&rig, cx),
        OnboardingStage::Review,
        "Escape is ignored"
    );
    assert_eq!(rig.depth(cx), 1);
    let skip = rig.id(cx, "skip");
    assert!(!rig.focus(cx, &skip), "Skip Setup is disabled");
    assert_eq!(rig.port.dismisses.get(), 0);
    assert!(rig.closed.borrow().is_empty());

    rig.editor.release_save();
    rig.sim.render(cx);
    assert_eq!(*rig.closed.borrow(), [Some("My Game".to_owned())]);
    assert_eq!(rig.port.dismisses.get(), 1);
}

#[gpui::test]
fn a_second_save_while_one_runs_writes_nothing_more(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |port, editor| {
        *port.immediate.borrow_mut() = Some(Ok(snapshot("10:00")));
        editor.hold_save.set(true);
    });
    rig.open(cx, None);
    save_my_game(&rig, cx);
    assert!(rig.vm(cx, OnboardingWizard::is_saving));
    let save = rig.id(cx, "save");
    assert!(!rig.focus(cx, &save), "Save is disabled while saving");

    let wizard = rig.wizard(cx);
    for _ in 0..2 {
        wizard.update(cx, OnboardingWizardView::save_requested);
    }
    rig.sim.render(cx);
    assert_eq!(*rig.editor.saves.borrow(), ["My Game"], "one save only");

    rig.editor.release_save();
    rig.sim.render(cx);
    assert_eq!(
        *rig.closed.borrow(),
        [Some("My Game".to_owned())],
        "told once"
    );
    assert_eq!(rig.port.dismisses.get(), 1);
}

#[gpui::test]
fn escape_during_a_running_skip_dismissal_does_not_ask_again(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |port, _| {
        port.hold_dismiss.set(true);
    });
    rig.open(cx, None);
    rig.fill(cx, ProfileField::GameName, "Half typed");
    rig.press(cx, "skip");
    assert_eq!(rig.depth(cx), 2, "the skip is confirmed first");
    cx.executor().advance_clock(Duration::from_millis(400));
    rig.sim.render(cx);
    rig.sim.tap_key(cx, "tab");
    rig.sim.tap_key(cx, "enter");
    assert_eq!(rig.port.dismisses.get(), 1, "the dismissal started");
    assert!(rig.vm(cx, OnboardingWizard::is_busy));
    assert_eq!(rig.depth(cx), 1, "the confirm closed");

    rig.sim.tap_key(cx, "escape");
    assert_eq!(rig.depth(cx), 1, "Escape opened no second confirm");
    assert!(rig.closed.borrow().is_empty());

    rig.port.release_dismiss();
    rig.sim.render(cx);
    assert_eq!(*rig.closed.borrow(), [None]);
    assert_eq!(rig.depth(cx), 0);
}

#[gpui::test]
fn a_modal_closed_under_a_running_save_blocks_reopening_until_the_save_ends(
    cx: &mut TestAppContext,
) {
    let rig = rig(cx, false, |port, editor| {
        *port.immediate.borrow_mut() = Some(Ok(snapshot("10:00")));
        editor.hold_save.set(true);
    });
    rig.open(cx, None);
    save_my_game(&rig, cx);
    let modal = rig.read(cx, |wizard, _| wizard.modal).expect("open");
    rig.window(cx, |h, _, cx| h.overlays.close(modal, cx));
    rig.sim.render(cx);
    assert_eq!(*rig.closed.borrow(), [None], "the opener heard once");
    assert!(
        !rig.read(cx, |wizard, _| wizard.save_pending),
        "the wizard no longer waits for the save"
    );

    assert!(
        !rig.try_open(cx, None),
        "the editor is still saving: nothing opens"
    );
    assert_eq!(rig.depth(cx), 0);

    rig.editor.release_save();
    rig.sim.render(cx);
    assert_eq!(*rig.closed.borrow(), [None], "the save's end tells nobody");
    assert_eq!(rig.port.dismisses.get(), 0);

    rig.open(cx, None);
    assert_eq!(rig.depth(cx), 1);
    assert_eq!(stage(&rig, cx), OnboardingStage::IdentityGame);
    assert_eq!(rig.text(cx, ProfileField::ProfileName), "", "blank again");
    assert!(rig.read(cx, |wizard, app| wizard.model(app).saved_name().is_none()));
}

#[gpui::test]
fn a_probe_answered_after_a_reopen_is_dropped(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |_, _| {});
    rig.open(cx, None);
    assert_eq!(rig.port.held(), 1, "the first opening's probe is held");
    rig.press(cx, "skip");
    assert_eq!(*rig.closed.borrow(), [None]);

    rig.open(cx, None);
    assert_eq!(rig.port.held(), 2);
    rig.port.answer(Ok(snapshot("old")));
    rig.sim.render(cx);
    assert!(
        rig.vm(cx, |vm| vm.readiness().snapshot.is_none()
            && vm.readiness().is_running),
        "the first opening's answer shows nothing and ends nothing"
    );
    rig.port.answer(Ok(snapshot("new")));
    rig.sim.render(cx);
    assert!(rig.vm(cx, |vm| {
        let view = vm.readiness();
        !view.is_running && view.last_checked == Some("new")
    }));
}

#[gpui::test]
fn a_trainer_field_of_a_native_launch_is_not_shown(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |_, _| {});
    rig.open(cx, None);
    native(&rig, cx);
    let wizard = rig.wizard(cx);
    wizard.update(cx, |wizard, wcx| {
        wizard.show_field(ProfileField::TrainerPath, wcx);
    });
    rig.sim.render(cx);
    assert_eq!(
        stage(&rig, cx),
        OnboardingStage::IdentityGame,
        "no Trainer stage"
    );
    assert!(rig.read(cx, |wizard, _| wizard.wanted_focus.is_none()));
}

#[gpui::test]
fn fixing_the_field_a_refused_save_named_clears_its_banner(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |port, _| {
        *port.immediate.borrow_mut() = Some(Ok(snapshot("10:00")));
    });
    rig.open(cx, None);
    native(&rig, cx);
    rig.fill(cx, ProfileField::ProfileName, "Game");
    rig.fill(cx, ProfileField::GameName, "Game");
    rig.to_review(cx);
    // The editor refuses (no executable path) and takes the wizard to the field.
    let wizard = rig.wizard(cx);
    wizard.update(cx, |wizard, wcx| {
        wizard.send(
            crosshook_view_model::onboarding::OnboardingIntent::Save {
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
    assert!(
        banner(&rig, cx).is_some_and(|text| text.contains("executable")),
        "{:?}",
        banner(&rig, cx)
    );
    rig.sim.render(cx);
    assert!(
        banner(&rig, cx).is_some(),
        "the banner stays while the draft is as it was"
    );

    rig.fill(cx, ProfileField::ExecutablePath, "/games/game.sh");
    assert_eq!(banner(&rig, cx), None, "fixing the field clears it");
    assert!(!rig.drawn(cx, "onboarding.banner"));
    rig.to_review(cx);
    rig.press(cx, "save");
    assert_eq!(*rig.closed.borrow(), [Some("Game".to_owned())]);
}

#[gpui::test]
fn any_edit_after_a_failed_save_clears_its_banner_and_a_retry_works(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |port, editor| {
        *port.immediate.borrow_mut() = Some(Ok(snapshot("10:00")));
        *editor.fail_save.borrow_mut() = Some(failure("disk full"));
    });
    rig.open(cx, None);
    save_my_game(&rig, cx);
    assert!(banner(&rig, cx).is_some_and(|text| text.contains("disk full")));
    rig.sim.render(cx);
    assert!(banner(&rig, cx).is_some(), "unchanged draft, same banner");

    rig.fill(cx, ProfileField::GameName, "My Game 2");
    assert_eq!(banner(&rig, cx), None, "an edit retires the stale banner");

    rig.editor.fail_save.borrow_mut().take();
    rig.press(cx, "save");
    assert_eq!(*rig.closed.borrow(), [Some("My Game".to_owned())]);
}

#[gpui::test]
fn the_host_tools_handoff_does_nothing_while_a_save_runs(cx: &mut TestAppContext) {
    use std::cell::Cell;
    use std::rc::Rc;

    let rig = rig(cx, false, |port, editor| {
        *port.immediate.borrow_mut() = Some(Ok(snapshot("10:00")));
        editor.hold_save.set(true);
    });
    let opened = Rc::new(Cell::new(0));
    let counted = opened.clone();
    rig.wizard(cx).update(cx, |wizard, _| {
        wizard.host_tools = Some(Rc::new(move |_, _| counted.set(counted.get() + 1)));
    });
    rig.open(cx, None);
    save_my_game(&rig, cx);
    assert!(rig.vm(cx, OnboardingWizard::is_saving));

    let handoff = rig.id(cx, crate::screens::onboarding::OPEN_HOST_TOOLS);
    assert!(!rig.focus(cx, &handoff), "the handoff is disabled");
    rig.wizard(cx)
        .update(cx, OnboardingWizardView::open_host_tools);
    rig.sim.render(cx);
    assert_eq!(rig.depth(cx), 1, "the wizard stays open");
    assert_eq!(opened.get(), 0);
    assert!(rig.closed.borrow().is_empty());

    rig.editor.release_save();
    rig.sim.render(cx);
    assert_eq!(*rig.closed.borrow(), [Some("My Game".to_owned())]);
    assert_eq!(opened.get(), 0, "a finished save never opens Host Tools");
}
