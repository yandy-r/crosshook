//! The Update tab in the real shell: mounting lists the `proton_run`
//! profiles, selecting one fills the runtime paths and the cover source, the
//! confirmation, validate/start, the streamed updater output, completion and
//! failure, cancel, stale loads and immediate completion.

use super::tests_support::*;
use crosshook_view_model::install::{
    InstallTab, UpdateField, UpdateIntent, UpdateStage, UpdateStartError, UpdateValidationError,
    UpdateValidationOutcome,
};
use crosshook_view_model::ServiceErrorKind;
use crosshook_widgets::focus::FocusId;
use gpui::TestAppContext;

use crate::bridge::LogUpdate;

fn open_update(cx: &mut TestAppContext, update: UpdateFake) -> Opened<'_> {
    let mut o = open(cx, InstallFake::default(), update, ReviewFake::default());
    o.select_tab(InstallTab::Update);
    o
}

#[gpui::test]
fn the_update_tab_mounts_once_and_lists_proton_run_profiles(cx: &mut TestAppContext) {
    let update = UpdateFake::default();
    update.0.borrow_mut().list = vec!["alpha".to_owned(), "beta".to_owned()];
    let mut o = open_update(cx, update.clone());
    assert_eq!(o.tab(), InstallTab::Update);
    assert_eq!(o.update.calls(), ["list", "proton"]);
    let profiles = o
        .screen
        .read_with(o.cx, |screen, _| screen.update_model().profiles().to_vec());
    assert_eq!(profiles.as_slice(), ["alpha", "beta"]);
    assert!(!o
        .screen
        .read_with(o.cx, |screen, _| screen.update_model().can_start()));
    // Switching tabs and back keeps the mounted state but refreshes profiles.
    o.select_tab(InstallTab::Install);
    o.select_tab(InstallTab::Update);
    assert_eq!(
        o.update
            .calls()
            .iter()
            .filter(|call| *call == "list")
            .count(),
        2
    );
    assert_eq!(
        o.update
            .calls()
            .iter()
            .filter(|call| *call == "proton")
            .count(),
        1
    );
}

#[gpui::test]
fn selecting_a_profile_fills_the_paths_and_the_cover_source(cx: &mut TestAppContext) {
    let update = UpdateFake::default();
    update.0.borrow_mut().list = vec!["alpha".to_owned(), "beta".to_owned()];
    let mut o = open_update(cx, update.clone());
    o.send_update(UpdateIntent::SelectProfile {
        name: "alpha".to_owned(),
    });
    assert!(o.update.calls().contains(&"load:alpha".to_owned()));
    let (proton, prefix, selected, cover) = o.screen.read_with(o.cx, |screen, _| {
        let model = screen.update_model();
        (
            model.field_text(UpdateField::ProtonPath).to_owned(),
            model.field_text(UpdateField::PrefixPath).to_owned(),
            model.selected_profile().to_owned(),
            model.cover_source().cloned(),
        )
    });
    assert_eq!(proton, PROTON);
    assert_eq!(prefix, PREFIX);
    assert_eq!(selected, "alpha");
    assert_eq!(
        cover.map(|cover| (cover.steam_app_id, cover.custom_cover_art_path)),
        Some((Some("1599470".to_owned()), "/covers/game.png".to_owned()))
    );
    // The updater path completes the gate.
    assert!(!o
        .screen
        .read_with(o.cx, |screen, _| screen.update_model().can_start()));
    o.send_update(UpdateIntent::SetField {
        field: UpdateField::UpdaterPath,
        value: UPDATER.to_owned(),
    });
    assert!(o
        .screen
        .read_with(o.cx, |screen, _| screen.update_model().can_start()));
    // An edit clears the field's error only.
    o.send_update(UpdateIntent::SetField {
        field: UpdateField::PrefixPath,
        value: "/edited".to_owned(),
    });
    assert_eq!(
        o.screen.read_with(o.cx, |screen, _| {
            screen
                .update_model()
                .field_text(UpdateField::PrefixPath)
                .to_owned()
        }),
        "/edited"
    );
}

#[gpui::test]
fn a_failed_list_or_load_keeps_the_state_and_reports_the_error(cx: &mut TestAppContext) {
    let update = UpdateFake::default();
    update.0.borrow_mut().list_error = Some("db locked".to_owned());
    let mut o = open_update(cx, update.clone());
    assert_eq!(
        o.screen.read_with(o.cx, |screen, _| {
            screen.update_model().profiles_error().map(str::to_owned)
        }),
        Some("Failed to load profiles: db locked".to_owned())
    );
    assert!(o.screen.read_with(o.cx, |screen, _| screen
        .update_model()
        .profiles()
        .is_empty()));

    // A retry that succeeds clears the error; a profile that fails to load
    // is reported while the previous selection stays.
    update.0.borrow_mut().list = vec!["alpha".to_owned(), "beta".to_owned()];
    update.0.borrow_mut().list_error = None;
    update
        .0
        .borrow_mut()
        .loads
        .insert("beta".to_owned(), Err("db locked".to_owned()));
    o.send_update(UpdateIntent::ReloadProfiles);
    assert_eq!(
        o.screen.read_with(o.cx, |screen, _| screen
            .update_model()
            .profiles_error()
            .map(str::to_owned)),
        Some("1 profile(s) could not be loaded.".to_owned())
    );
    o.send_update(UpdateIntent::SelectProfile {
        name: "alpha".to_owned(),
    });
    o.send_update(UpdateIntent::SelectProfile {
        name: "beta".to_owned(),
    });
    assert_eq!(
        o.screen.read_with(o.cx, |screen, _| {
            screen.update_model().general_error().map(str::to_owned)
        }),
        Some("Failed to load profile \"beta\": db locked".to_owned())
    );
    assert_eq!(
        o.screen.read_with(o.cx, |screen, _| {
            screen.update_model().selected_profile().to_owned()
        }),
        "alpha",
        "the selection that loaded stays"
    );
    assert!(o.screen.read_with(o.cx, |screen, _| {
        screen.update_model().field_text(UpdateField::ProtonPath) == PROTON
    }));
}

#[gpui::test]
fn confirmation_validates_starts_streams_and_completes(cx: &mut TestAppContext) {
    let update = UpdateFake::default();
    update.0.borrow_mut().list = vec!["alpha".to_owned()];
    let mut o = open_update(cx, update.clone());
    o.send_update(UpdateIntent::SelectProfile {
        name: "alpha".to_owned(),
    });
    o.send_update(UpdateIntent::SetField {
        field: UpdateField::UpdaterPath,
        value: UPDATER.to_owned(),
    });
    o.send_update(UpdateIntent::StartPressed);
    assert_eq!(o.overlay_depth(), 1, "Apply Update asks for confirmation");
    assert!(!o.update.calls().iter().any(|call| call == "validate"));
    o.key("escape");
    assert_eq!(o.overlay_depth(), 0);
    assert_eq!(o.update_stage(), UpdateStage::Idle);

    o.send_update(UpdateIntent::StartPressed);
    o.confirm();
    assert_eq!(o.update_stage(), UpdateStage::Running);
    assert_eq!(o.run_tasks(), 1);
    assert!(o.update.calls().contains(&"validate".to_owned()));
    assert!(o.update.calls().contains(&"start".to_owned()));
    let sent = update
        .0
        .borrow()
        .forms
        .last()
        .cloned()
        .expect("the start's request");
    assert_eq!(sent.profile_name, "alpha");
    assert_eq!(sent.updater_path, UPDATER);

    o.update.send(
        0,
        crate::bridge::UpdaterUpdate::Log {
            run_id: String::new(),
            update: LogUpdate::Lines(vec!["patching".to_owned()]),
        },
    );
    o.update.finish(0, Some(0), None);
    o.cx.run_until_parked();
    assert_eq!(o.update_stage(), UpdateStage::Complete);
    assert!(o.update_log_text().contains("patching"));
    assert_eq!(
        o.screen.read_with(o.cx, |screen, _| screen
            .update_model()
            .helper_log_path()
            .map(str::to_owned)),
        Some("/logs/update-1.log".to_owned())
    );
    assert_eq!(o.run_tasks(), 0);
    assert!(o
        .screen
        .read_with(o.cx, |screen, _| screen.update_model().can_start()));
}

#[gpui::test]
fn failures_carry_the_code_the_signal_and_keep_the_log(cx: &mut TestAppContext) {
    let update = UpdateFake::default();
    update.0.borrow_mut().list = vec!["alpha".to_owned()];
    let mut o = open_update(cx, update.clone());
    o.send_update(UpdateIntent::SelectProfile {
        name: "alpha".to_owned(),
    });
    o.send_update(UpdateIntent::SetField {
        field: UpdateField::UpdaterPath,
        value: UPDATER.to_owned(),
    });
    o.send_update(UpdateIntent::StartPressed);
    o.confirm();
    o.update.send(
        0,
        crate::bridge::UpdaterUpdate::Log {
            run_id: String::new(),
            update: LogUpdate::Lines(vec!["retained".to_owned()]),
        },
    );
    o.update.finish(0, Some(3), None);
    o.cx.run_until_parked();
    assert_eq!(o.update_stage(), UpdateStage::Failed);
    assert_eq!(
        o.screen.read_with(o.cx, |screen, _| screen
            .update_model()
            .error()
            .map(str::to_owned)),
        Some("Update process exited with code 3.".to_owned())
    );
    assert!(o.update_log_text().contains("retained"));
    assert_eq!(
        o.screen.read_with(o.cx, |screen, _| screen
            .update_model()
            .helper_log_path()
            .map(str::to_owned)),
        Some("/logs/update-1.log".to_owned()),
        "the start's log path stays visible after the failure"
    );

    // A signalled run after Cancel is a cancelled run (the second run).
    o.send_update(UpdateIntent::StartPressed);
    o.confirm();
    assert_eq!(o.update_stage(), UpdateStage::Running);
    o.send_update(UpdateIntent::Cancel);
    assert_eq!(o.update_stage(), UpdateStage::Cancelling);
    assert!(o.update.calls().contains(&"cancel".to_owned()));
    o.update.finish(1, None, Some(15));
    o.cx.run_until_parked();
    assert_eq!(o.update_stage(), UpdateStage::Cancelled);
    assert_eq!(o.run_tasks(), 0);
}

#[gpui::test]
fn the_rendered_cancel_button_ends_the_run_cancelled_and_keeps_its_output(cx: &mut TestAppContext) {
    let update = UpdateFake::default();
    update.0.borrow_mut().list = vec!["alpha".to_owned()];
    let mut o = open_update(cx, update.clone());
    o.send_update(UpdateIntent::SelectProfile {
        name: "alpha".to_owned(),
    });
    o.send_update(UpdateIntent::SetField {
        field: UpdateField::UpdaterPath,
        value: UPDATER.to_owned(),
    });
    o.send_update(UpdateIntent::StartPressed);
    o.confirm();
    assert_eq!(o.update_stage(), UpdateStage::Running);

    o.update.send(
        0,
        crate::bridge::UpdaterUpdate::Log {
            run_id: String::new(),
            update: LogUpdate::Lines(vec!["partial update output".to_owned()]),
        },
    );
    o.cx.run_until_parked();
    assert!(o.screen.read_with(o.cx, |screen, _| {
        let model = screen.update_model();
        model.log_visible() && model.has_output()
    }));
    assert!(o.update_log_text().contains("partial update output"));

    let cancel = FocusId::from("install.update.cancel");
    let drawn = o.shell.update_in(o.cx, |shell, window, cx| {
        shell.focus_control(&cancel, window, cx)
    });
    assert!(drawn, "the running update draws its Cancel button");
    o.key("enter");
    assert_eq!(o.update_stage(), UpdateStage::Cancelling);
    assert!(o.update.calls().iter().any(|call| call == "cancel"));

    o.update.finish(0, None, Some(15));
    o.cx.run_until_parked();
    assert_eq!(o.update_stage(), UpdateStage::Cancelled);
    assert_eq!(o.run_tasks(), 0);
    assert!(o.update_log_text().contains("partial update output"));
}

#[gpui::test]
fn immediate_completion_right_after_the_start_is_not_lost(cx: &mut TestAppContext) {
    let update = UpdateFake::default();
    update.0.borrow_mut().list = vec!["alpha".to_owned()];
    let mut o = open_update(cx, update.clone());
    o.send_update(UpdateIntent::SelectProfile {
        name: "alpha".to_owned(),
    });
    o.send_update(UpdateIntent::SetField {
        field: UpdateField::UpdaterPath,
        value: UPDATER.to_owned(),
    });
    o.send_update(UpdateIntent::StartPressed);
    o.confirm();
    assert_eq!(o.run_tasks(), 1);
    o.update.finish(0, Some(0), None);
    o.cx.run_until_parked();
    assert_eq!(o.update_stage(), UpdateStage::Complete);
    assert_eq!(o.run_tasks(), 0);
}

#[gpui::test]
fn validation_rejections_start_errors_and_stale_loads(cx: &mut TestAppContext) {
    let update = UpdateFake::default();
    update.0.borrow_mut().list = vec!["alpha".to_owned(), "beta".to_owned()];
    let mut o = open_update(cx, update.clone());
    // Two selections in a row: only the newest load applies.
    o.screen.update(o.cx, |screen, cx| {
        screen.send_update(
            UpdateIntent::SelectProfile {
                name: "alpha".to_owned(),
            },
            cx,
        );
        screen.send_update(
            UpdateIntent::SelectProfile {
                name: "beta".to_owned(),
            },
            cx,
        );
    });
    o.cx.run_until_parked();
    assert_eq!(
        o.screen.read_with(o.cx, |screen, _| screen
            .update_model()
            .selected_profile()
            .to_owned()),
        "beta"
    );
    o.send_update(UpdateIntent::SetField {
        field: UpdateField::UpdaterPath,
        value: UPDATER.to_owned(),
    });
    update.0.borrow_mut().validate = Some(UpdateValidationOutcome::Invalid(
        UpdateValidationError::UpdaterPathNotWindowsExecutable,
    ));
    o.send_update(UpdateIntent::StartPressed);
    o.confirm();
    assert_eq!(o.update_stage(), UpdateStage::Idle);
    assert_eq!(
        o.screen.read_with(o.cx, |screen, _| {
            screen
                .update_model()
                .field_error(UpdateField::UpdaterPath)
                .map(str::to_owned)
        }),
        Some("The updater executable path must point to a Windows .exe file.".to_owned())
    );
    assert!(!o.update.calls().iter().any(|call| call == "start"));

    // The window's busy slot and a prefix conflict stay distinct.
    update.0.borrow_mut().validate = None;
    update.0.borrow_mut().start_error = Some(UpdateStartError::Busy);
    o.send_update(UpdateIntent::StartPressed);
    o.confirm();
    assert_eq!(o.update_stage(), UpdateStage::Busy);
    o.send_update(UpdateIntent::Cancel);
    assert_eq!(o.update_stage(), UpdateStage::Idle);
    let conflict = error(
        ServiceErrorKind::Conflict,
        "another operation is already running for this prefix",
    );
    update.0.borrow_mut().start_error = Some(UpdateStartError::Runtime(conflict.clone()));
    o.send_update(UpdateIntent::StartPressed);
    o.confirm();
    assert_eq!(o.update_stage(), UpdateStage::Failed);
    assert_eq!(
        o.screen.read_with(o.cx, |screen, _| screen
            .update_model()
            .error()
            .map(str::to_owned)),
        Some(conflict.message.clone())
    );
}

#[gpui::test]
fn foreign_events_and_a_reset_run_are_ignored(cx: &mut TestAppContext) {
    let update = UpdateFake::default();
    update.0.borrow_mut().list = vec!["alpha".to_owned()];
    let mut o = open_update(cx, update.clone());
    o.send_update(UpdateIntent::SelectProfile {
        name: "alpha".to_owned(),
    });
    o.send_update(UpdateIntent::SetField {
        field: UpdateField::UpdaterPath,
        value: UPDATER.to_owned(),
    });
    o.send_update(UpdateIntent::StartPressed);
    o.confirm();
    o.update.send(
        0,
        crate::bridge::UpdaterUpdate::Finished {
            run_id: "foreign".to_owned(),
            completion: None,
        },
    );
    o.cx.run_until_parked();
    assert_eq!(o.update_stage(), UpdateStage::Running);
    o.send_update(UpdateIntent::Reset);
    assert_eq!(o.update_stage(), UpdateStage::Idle);
    assert!(o.update.calls().contains(&"cancel".to_owned()));
    o.update.finish(0, Some(0), None);
    o.cx.run_until_parked();
    assert_eq!(o.update_stage(), UpdateStage::Idle);
    assert_eq!(o.run_tasks(), 0);
    // The profile list and selection survive a reset only as Classic keeps
    // the list; the form is empty.
    assert_eq!(
        o.screen
            .read_with(o.cx, |screen, _| screen.update_model().profiles().to_vec())
            .as_slice(),
        ["alpha"]
    );
    assert!(o.screen.read_with(o.cx, |screen, _| screen
        .update_model()
        .selected_profile()
        .is_empty()));
}

#[gpui::test]
fn a_partial_profile_load_keeps_the_target_select_drawn(cx: &mut TestAppContext) {
    let update = UpdateFake::default();
    update.0.borrow_mut().list = vec!["good".to_owned(), "bad".to_owned()];
    update
        .0
        .borrow_mut()
        .loads
        .insert("bad".to_owned(), Err("unreadable".to_owned()));
    let o = open_update(cx, update);
    assert_eq!(
        o.screen.read_with(o.cx, |screen, _| {
            screen.update_model().profiles_error().map(str::to_owned)
        }),
        Some("1 profile(s) could not be loaded.".to_owned())
    );
    let drawn = o.shell.update_in(o.cx, |shell, window, cx| {
        shell.focus_control(
            &crosshook_widgets::focus::FocusId::from("install.update.profile"),
            window,
            cx,
        )
    });
    assert!(
        drawn,
        "a partial-load warning does not replace the target picker"
    );
}
