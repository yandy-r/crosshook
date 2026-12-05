//! The Install tab in the real shell: the gate and the debounced default
//! prefix, confirmation, validate/start, the streamed installer output, cancel
//! at both steps, owner-busy versus prefix-conflict, immediate completion,
//! stale results, the review (open once, reopen, dirty guards, save errors)
//! and reset.

use std::time::Duration;

use super::tests_support::*;

use crate::bridge::GeneratedProfile;
use crosshook_view_model::install::{
    InstallField, InstallIntent, InstallResult, InstallStage, InstallStartError,
    InstallValidationError, InstallValidationOutcome,
};
use crosshook_view_model::ServiceErrorKind;
use crosshook_widgets::focus::FocusId;
use gpui::TestAppContext;

use crate::bridge::{InstalledGame, LogUpdate};

pub(super) fn installed(profile_name: &str) -> InstalledGame {
    InstalledGame {
        result: InstallResult {
            succeeded: true,
            message: "Installer completed. Review the generated profile.".to_owned(),
            helper_log_path: LOG.to_owned(),
            profile_name: profile_name.to_owned(),
            needs_executable_confirmation: true,
            discovered_game_executable_candidates: vec![
                "/pfx/drive_c/Game/Game.exe".to_owned(),
                "/pfx/drive_c/Game/Launcher.exe".to_owned(),
            ],
            executable_path: "/pfx/drive_c/Game/Game.exe".to_owned(),
            working_directory: "/pfx/drive_c/Game".to_owned(),
        },
        profile: GeneratedProfile::for_test("/pfx/drive_c/Game/Game.exe", "/pfx/drive_c/Game"),
    }
}

#[gpui::test]
fn the_gate_requires_the_fields_and_the_default_prefix_is_debounced(cx: &mut TestAppContext) {
    let mut o = open(
        cx,
        InstallFake::default(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    assert!(!o
        .screen
        .read_with(o.cx, |screen, _| screen.install_model().can_start()));
    o.send_install(InstallIntent::InstallPressed);
    assert_eq!(
        o.overlay_depth(),
        0,
        "nothing to confirm while the gate is closed"
    );

    o.set(InstallField::ProfileName, "game");
    // The model asks at once; the screen waits Classic's 250 ms.
    assert!(!o.install.calls().iter().any(|call| call == "prefix"));
    o.cx.executor().advance_clock(Duration::from_millis(249));
    o.cx.run_until_parked();
    assert!(!o.install.calls().iter().any(|call| call == "prefix"));
    o.cx.executor().advance_clock(Duration::from_millis(1));
    o.cx.run_until_parked();
    assert!(o.install.calls().iter().any(|call| call == "prefix"));
    assert_eq!(
        o.screen.read_with(o.cx, |screen, _| {
            screen
                .install_model()
                .field_text(InstallField::PrefixPath)
                .to_owned()
        }),
        "/prefixes/game"
    );
    // Still missing the game name, the installer and Proton.
    assert!(!o
        .screen
        .read_with(o.cx, |screen, _| screen.install_model().can_start()));
    for (field, value) in [
        (InstallField::DisplayName, "Game"),
        (InstallField::InstallerPath, INSTALLER),
        (InstallField::ProtonPath, PROTON),
    ] {
        o.set(field, value);
    }
    assert!(o
        .screen
        .read_with(o.cx, |screen, _| screen.install_model().can_start()));
}

#[gpui::test]
fn the_install_tab_has_an_editable_manual_proton_path(cx: &mut TestAppContext) {
    let mut o = open(
        cx,
        InstallFake::default(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    o.step(crosshook_view_model::install::InstallStep::Runtime);
    let focused = o.shell.update_in(o.cx, |shell, window, cx| {
        shell.focus_control(&FocusId::from("install.game.proton_path"), window, cx)
    });
    assert!(focused, "the manual Proton path input is drawn");

    o.cx.simulate_input("/opt/proton-custom/proton");
    o.cx.run_until_parked();
    assert_eq!(
        o.screen.read_with(o.cx, |screen, _| screen
            .install_model()
            .field_text(InstallField::ProtonPath)
            .to_owned()),
        "/opt/proton-custom/proton"
    );
}

#[gpui::test]
fn confirmation_validates_starts_streams_and_opens_the_review_once(cx: &mut TestAppContext) {
    let mut o = open(
        cx,
        InstallFake::default(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    o.fill();
    o.send_install(InstallIntent::InstallPressed);
    assert_eq!(o.overlay_depth(), 1, "Install asks for confirmation");
    assert!(!o.install.calls().iter().any(|call| call == "validate"));
    // Escape declines; nothing starts.
    o.key("escape");
    assert_eq!(o.overlay_depth(), 0);
    assert_eq!(o.stage(), InstallStage::Idle);

    o.send_install(InstallIntent::InstallPressed);
    o.confirm();
    assert_eq!(o.stage(), InstallStage::Running);
    assert_eq!(o.install.calls(), ["proton", "prefix", "validate", "start"]);
    assert_eq!(o.run_tasks(), 1, "the run's feed is attached");
    assert!(!o.review_open());

    o.install.lines(0, &["extracting", "installing"]);
    o.install.finish(0, Some(Ok(installed("game"))));
    o.cx.run_until_parked();
    assert_eq!(o.stage(), InstallStage::ReviewRequired);
    assert_eq!(o.run_tasks(), 0, "Finished closes the feed");
    assert!(o.install_log_text().contains("extracting"));
    assert!(o.review_open(), "success opens the review once");
    assert_eq!(o.overlay_depth(), 1);
    assert!(o.review.calls().is_empty());
}

#[gpui::test]
fn immediate_logs_and_completion_right_after_the_start_are_not_lost(cx: &mut TestAppContext) {
    let mut o = open(
        cx,
        InstallFake::default(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    o.fill();
    o.start();
    assert_eq!(o.run_tasks(), 1);
    // The fake's channel buffers: output and the completion sent right after
    // the start arrive in order before the feed's first poll ends it.
    o.install.lines(0, &["instant"]);
    o.install.finish(0, Some(Ok(installed("game"))));
    o.cx.run_until_parked();
    assert_eq!(o.stage(), InstallStage::ReviewRequired);
    assert!(o.install_log_text().contains("instant"));
    assert_eq!(o.run_tasks(), 0);
    assert!(o.review_open());
}

#[gpui::test]
fn open_review_reopens_the_retained_draft_and_saving_closes_it(cx: &mut TestAppContext) {
    let mut o = open(
        cx,
        InstallFake::default(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    o.fill();
    o.start();
    o.install.finish(0, Some(Ok(installed("game"))));
    o.cx.run_until_parked();
    assert!(o.review_open());

    // Hide it (clean draft: no confirmation), then reopen from the page.
    o.key("escape");
    assert!(!o.review_open());
    assert_eq!(o.overlay_depth(), 0);
    o.send_install(InstallIntent::OpenReviewPressed);
    assert!(o.review_open());
    // Enter in the name field saves with the retained name.
    o.key("enter");
    assert_eq!(
        o.review.calls(),
        ["save:game"],
        "the save goes through the port"
    );
    assert!(
        !o.review_open(),
        "the review closes once the profile is saved"
    );
    assert_eq!(o.overlay_depth(), 0);
}

#[gpui::test]
fn a_fresh_manual_review_preserves_page_edits_after_a_save(cx: &mut TestAppContext) {
    let mut o = open(
        cx,
        InstallFake::default(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    o.fill();
    o.start();
    o.install.finish(0, Some(Ok(installed("game"))));
    o.cx.run_until_parked();
    o.key("enter");
    assert!(!o.review_open(), "the first save drops its session");

    o.set(
        InstallField::InstalledGameExecutablePath,
        "/pfx/drive_c/Game/Edited.exe",
    );
    o.send_install(InstallIntent::OpenReviewPressed);
    assert!(o.review_open());
    o.key("enter");

    let profiles = o.review.0.borrow().profiles.clone();
    assert_eq!(profiles.len(), 2);
    assert_eq!(
        profiles[1].game_profile().game.executable_path,
        "/pfx/drive_c/Game/Edited.exe"
    );
    assert_eq!(
        profiles[1].game_profile().runtime.working_directory,
        "/pfx/drive_c/Game"
    );
}

#[gpui::test]
fn a_picked_executable_updates_the_retained_review_and_its_save(cx: &mut TestAppContext) {
    let mut o = open(
        cx,
        InstallFake::default(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    o.fill();
    o.start();
    o.install.finish(0, Some(Ok(installed("game"))));
    o.cx.run_until_parked();
    o.key("escape");
    assert!(!o.review_open());

    o.send_install(InstallIntent::Browse(
        InstallField::InstalledGameExecutablePath,
    ));
    assert_eq!(
        o.screen.read_with(o.cx, |screen, _| screen
            .install_model()
            .field_text(InstallField::InstalledGameExecutablePath)
            .to_owned()),
        INSTALLER
    );
    assert!(o
        .screen
        .read_with(o.cx, |screen, _| screen.install.review.is_dirty()));

    o.send_install(InstallIntent::OpenReviewPressed);
    o.key("enter");
    let profiles = o.review.0.borrow().profiles.clone();
    assert_eq!(profiles.len(), 1);
    assert_eq!(profiles[0].game_profile().game.executable_path, INSTALLER);
}

#[gpui::test]
fn an_edit_during_save_survives_its_late_completion(cx: &mut TestAppContext) {
    let mut o = open(
        cx,
        InstallFake::default(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    o.review.0.borrow_mut().hold = true;
    o.fill();
    o.start();
    o.install.finish(0, Some(Ok(installed("game"))));
    o.cx.run_until_parked();
    o.key("enter");
    assert!(o.review_open());
    assert_eq!(o.review.calls(), ["save:game"]);

    o.set(
        InstallField::InstalledGameExecutablePath,
        "/pfx/drive_c/Game/Edited.exe",
    );
    o.review.resolve(0);
    o.cx.run_until_parked();
    assert!(
        o.review_open(),
        "the superseded save must not close the edited review"
    );
    assert_eq!(o.review.calls().len(), 1);

    o.screen
        .update(o.cx, super::InstallScreen::save_review_for_test);
    assert_eq!(o.review.calls(), ["save:game", "save:game"]);
    o.review.resolve(1);
    o.cx.run_until_parked();
    assert!(!o.review_open(), "the edited draft saves on the retry");
    assert_eq!(o.review.calls(), ["save:game", "save:game"]);
    let profiles = o.review.0.borrow().profiles.clone();
    assert_eq!(profiles.len(), 2);
    assert_eq!(
        profiles[1].game_profile().game.executable_path,
        "/pfx/drive_c/Game/Edited.exe"
    );
}

#[gpui::test]
fn save_errors_stay_in_the_dialog_and_a_retry_saves(cx: &mut TestAppContext) {
    let mut o = open(
        cx,
        InstallFake::default(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    o.review.0.borrow_mut().result = Some(Err("profile name is invalid".to_owned()));
    o.fill();
    o.start();
    o.install.finish(0, Some(Ok(installed("game"))));
    o.cx.run_until_parked();
    o.key("enter");
    assert!(o.review_open(), "a failed save keeps the review open");
    assert_eq!(o.review.calls().len(), 1);
    o.key("enter");
    o.key("enter");
    assert!(!o.review_open(), "the second attempt succeeds");
    assert_eq!(o.review.calls().len(), 2);
}

#[gpui::test]
fn saving_the_review_merges_live_form_edits(cx: &mut TestAppContext) {
    let mut o = open(
        cx,
        InstallFake::default(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    o.fill();
    o.start();
    o.install.finish(0, Some(Ok(installed("game"))));
    o.cx.run_until_parked();
    assert!(o.review_open());
    // Edit identity and art after the review opened: the save must use the
    // live form, not the base captured when it first opened.
    o.set(InstallField::DisplayName, "Edited Game");
    o.set(InstallField::CustomCoverArtPath, "/art/edited.png");
    o.key("enter");
    let profiles = o.review.0.borrow().profiles.clone();
    assert_eq!(profiles.len(), 1);
    let saved = profiles[0].game_profile();
    assert_eq!(saved.game.name, "Edited Game");
    assert_eq!(saved.game.custom_cover_art_path, "/art/edited.png");
    assert_eq!(saved.game.executable_path, "/pfx/drive_c/Game/Game.exe");
}

#[gpui::test]
fn a_dirty_review_asks_before_hiding_and_keeps_the_edits_when_kept(cx: &mut TestAppContext) {
    let mut o = open(
        cx,
        InstallFake::default(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    o.fill();
    o.start();
    o.install.finish(0, Some(Ok(installed("game"))));
    o.cx.run_until_parked();
    // Edit the name: the draft is dirty.
    o.key("shift-,"); // "<" is not a valid profile name character; any edit dirties
    o.cx.run_until_parked();
    o.key("escape");
    assert_eq!(o.overlay_depth(), 2, "a dirty draft asks before hiding");
    // Keep editing: the question closes, the review stays.
    o.key("escape");
    assert_eq!(o.overlay_depth(), 1);
    assert!(o.review_open());
    // Hide it for real.
    o.key("escape");
    assert_eq!(o.overlay_depth(), 2);
    o.cx.executor()
        .advance_clock(crosshook_widgets::overlay::CONFIRM_ARM_DELAY);
    o.cx.run_until_parked();
    o.key("tab enter");
    assert!(!o.review_open(), "Hide review closes the modal");
    assert_eq!(o.overlay_depth(), 0);
    // The edits survive: reopening shows the same dirty draft.
    o.send_install(InstallIntent::OpenReviewPressed);
    assert!(o.review_open());
    assert!(o
        .screen
        .read_with(o.cx, |screen, _| screen.install.review.is_dirty()));
}

#[gpui::test]
fn reset_and_retry_ask_before_discarding_a_dirty_review(cx: &mut TestAppContext) {
    let mut o = open(
        cx,
        InstallFake::default(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    o.fill();
    o.start();
    o.install.finish(0, Some(Ok(installed("game"))));
    o.cx.run_until_parked();
    // Select the other candidate: the draft differs from what was produced.
    o.send_install(InstallIntent::SelectCandidate { index: 1 });
    assert!(o
        .screen
        .read_with(o.cx, |screen, _| screen.install.review.is_dirty()));

    o.screen.update(o.cx, super::InstallScreen::reset_install);
    o.cx.run_until_parked();
    assert_eq!(o.overlay_depth(), 2, "Reset asks first");
    // Keep the current draft.
    o.key("escape");
    assert_eq!(o.overlay_depth(), 1);
    assert!(o.review_open());
    assert_eq!(o.stage(), InstallStage::ReadyToSave);

    // Retry (Install asks for its confirmation after the discard question).
    o.send_install(InstallIntent::InstallPressed);
    assert_eq!(
        o.overlay_depth(),
        2,
        "a retry asks before discarding the draft"
    );
    o.cx.executor()
        .advance_clock(crosshook_widgets::overlay::CONFIRM_ARM_DELAY);
    o.cx.run_until_parked();
    o.key("tab enter");
    assert_eq!(
        o.overlay_depth(),
        2,
        "Install's confirmation is next, with the draft still retained"
    );
    assert!(o.review_open());
    // Accepting Install must not re-ask the dirty question: the run starts
    // and the retained review is discarded only now.
    o.confirm();
    assert_eq!(o.stage(), InstallStage::Running);
    assert!(!o.review_open());
}

#[gpui::test]
fn a_newer_result_asks_before_replacing_a_dirty_draft(cx: &mut TestAppContext) {
    let mut o = open(
        cx,
        InstallFake::default(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    o.fill();
    o.start();
    o.install.finish(0, Some(Ok(installed("game"))));
    o.cx.run_until_parked();
    o.send_install(InstallIntent::SelectCandidate { index: 1 });
    // A second install finishes while the first draft is dirty.
    o.key("escape");
    o.cx.executor()
        .advance_clock(crosshook_widgets::overlay::CONFIRM_ARM_DELAY);
    o.cx.run_until_parked();
    o.key("tab enter");
    assert!(!o.review_open());
    // A second run finishes while the dirty draft is retained (the page's
    // own retry would ask first; a run already in flight does not).
    o.send_install(InstallIntent::StartConfirmed);
    assert_eq!(o.stage(), InstallStage::Running);
    assert!(o
        .screen
        .read_with(o.cx, |screen, _| screen.install.review.is_dirty()));
    o.install.finish(1, Some(Ok(installed("game-2"))));
    o.cx.run_until_parked();
    assert_eq!(o.overlay_depth(), 1, "Replace the current review draft?");
    // Keep the current draft: the page's final executable follows it.
    o.key("escape");
    assert_eq!(o.overlay_depth(), 0);
    assert!(o.screen.read_with(o.cx, |screen, _| {
        screen
            .install_model()
            .field_text(InstallField::InstalledGameExecutablePath)
            == "/pfx/drive_c/Game/Launcher.exe"
    }));
}

#[gpui::test]
fn cancel_during_preparation_and_running(cx: &mut TestAppContext) {
    let mut o = open(
        cx,
        InstallFake::default(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    o.fill();
    // Cancel before the validation answer is applied: nothing starts.
    o.screen.update(o.cx, |screen, cx| {
        screen.send_install(InstallIntent::StartConfirmed, cx);
        screen.send_install(InstallIntent::Cancel, cx);
    });
    o.cx.run_until_parked();
    assert_eq!(o.stage(), InstallStage::Cancelled);
    assert!(!o.install.calls().iter().any(|call| call == "start"));
    assert!(o.install.calls().iter().any(|call| call == "cancel"));

    // Cancel while running: the run ends cancelled and keeps its output.
    o.start();
    assert_eq!(o.stage(), InstallStage::Running);
    o.install.lines(0, &["partial"]);
    o.send_install(InstallIntent::Cancel);
    assert_eq!(o.stage(), InstallStage::Cancelling);
    o.install.finish(
        0,
        Some(Err(error(
            ServiceErrorKind::Cancelled,
            "The installer was cancelled.",
        ))),
    );
    o.cx.run_until_parked();
    assert_eq!(o.stage(), InstallStage::Cancelled);
    assert_eq!(o.run_tasks(), 0);
    assert!(o.install_log_text().contains("partial"));
}

#[gpui::test]
fn owner_busy_and_prefix_conflict_are_distinct(cx: &mut TestAppContext) {
    let mut o = open(
        cx,
        InstallFake::default(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    o.fill();
    o.install.0.borrow_mut().start_error = Some(InstallStartError::Busy);
    o.start();
    assert_eq!(o.stage(), InstallStage::Busy);
    assert!(o
        .screen
        .read_with(o.cx, |screen, _| screen.install_model().error().is_none()));
    o.send_install(InstallIntent::Cancel);
    assert_eq!(o.stage(), InstallStage::Idle);

    let conflict = error(
        ServiceErrorKind::Conflict,
        "another operation is already running for this prefix",
    );
    o.install.0.borrow_mut().start_error = Some(InstallStartError::Runtime(conflict.clone()));
    o.start();
    assert_eq!(o.stage(), InstallStage::Failed);
    assert_eq!(
        o.screen.read_with(o.cx, |screen, _| screen
            .install_model()
            .error()
            .map(str::to_owned)),
        Some(conflict.message.clone()),
        "a prefix conflict is a failure, not the window's busy slot"
    );
    assert!(!o
        .screen
        .read_with(o.cx, |screen, _| screen.install_model().can_cancel()));
}

#[gpui::test]
fn validation_rejections_and_run_failures_show_on_the_form(cx: &mut TestAppContext) {
    let mut o = open(
        cx,
        InstallFake::default(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    o.fill();
    o.install.0.borrow_mut().validate = Some(InstallValidationOutcome::Invalid(
        InstallValidationError::InstallerPathNotWindowsExecutable,
    ));
    o.start();
    assert_eq!(o.stage(), InstallStage::Idle);
    assert_eq!(
        o.screen.read_with(o.cx, |screen, _| {
            screen
                .install_model()
                .field_error(InstallField::InstallerPath)
                .map(str::to_owned)
        }),
        Some("The installer path must point to a Windows .exe file.".to_owned())
    );
    assert!(!o.install.calls().iter().any(|call| call == "start"));

    o.install.0.borrow_mut().validate = None;
    o.start();
    o.install.lines(0, &["before failure"]);
    let failure = error(
        ServiceErrorKind::Io,
        "The installer exited unsuccessfully with status code 1. Review the log file for details.",
    );
    o.install.finish(0, Some(Err(failure.clone())));
    o.cx.run_until_parked();
    assert_eq!(o.stage(), InstallStage::Failed);
    assert_eq!(
        o.screen.read_with(o.cx, |screen, _| screen
            .install_model()
            .error()
            .map(str::to_owned)),
        Some(failure.message.clone())
    );
    assert!(
        o.install_log_text().contains("before failure"),
        "the output stays"
    );
}

#[gpui::test]
fn stale_answers_are_ignored(cx: &mut TestAppContext) {
    let mut o = open(
        cx,
        InstallFake::default(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    o.fill();
    o.start();
    // A foreign run's events never land.
    o.install.send(
        0,
        crate::bridge::InstallerUpdate::Log {
            run_id: "foreign".to_owned(),
            update: LogUpdate::Lines(vec!["foreign".to_owned()]),
        },
    );
    o.install.finish(0, Some(Ok(installed("game"))));
    o.install.send(
        0,
        crate::bridge::InstallerUpdate::Finished {
            run_id: "foreign".to_owned(),
            completion: None,
        },
    );
    o.cx.run_until_parked();
    assert_eq!(o.stage(), InstallStage::ReviewRequired);
    assert!(!o.install_log_text().contains("foreign"));
    // Hide the clean review, then start again: Reset while running detaches
    // the old feed, so its late events never apply.
    o.key("escape");
    assert!(!o.review_open());
    o.send_install(InstallIntent::InstallPressed);
    o.confirm();
    assert_eq!(o.stage(), InstallStage::Running);
    o.send_install(InstallIntent::Reset);
    assert_eq!(o.stage(), InstallStage::Idle);
    o.install.lines(1, &["late"]);
    o.install.finish(1, Some(Ok(installed("late"))));
    o.cx.run_until_parked();
    assert_eq!(o.stage(), InstallStage::Idle);
    assert_eq!(o.run_tasks(), 0);
    assert!(!o.review_open());
    assert!(!o.install_log_text().contains("late"));
}
