//! The review step: the final executable, the candidates, the stage that
//! follows them, and the handoff to the review screen.

use super::*;
use crate::install::review::candidate_label;

fn open_review(source: InstallReviewSource) -> InstallEffect {
    E::OpenReview {
        source,
        payload: InstallReviewPayload {
            profile_name: NAME.to_owned(),
            candidates: crate::install::review::candidates_from_paths(
                &CANDIDATES
                    .iter()
                    .map(|c| (*c).to_owned())
                    .collect::<Vec<_>>(),
            ),
            helper_log_path: LOG.to_owned(),
            message: "Installer completed. Review the generated profile.".to_owned(),
        },
    }
}

#[test]
fn the_review_opens_on_success_and_manually_after() {
    let mut model = running();
    assert!(
        model.reduce(I::OpenReviewPressed).is_empty(),
        "nothing to review yet"
    );
    assert_eq!(
        model.reduce(finished(RUN, Some(Ok(result(&CANDIDATES))))),
        vec![open_review(InstallReviewSource::InstallComplete)]
    );
    assert!(model.can_review());
    assert_eq!(
        model.reduce(I::OpenReviewPressed),
        vec![open_review(InstallReviewSource::ManualVerify)]
    );
    // A failed install leaves nothing to review.
    let mut model = running();
    let _ = model.reduce(finished(
        RUN,
        Some(Err(error(ServiceErrorKind::Io, "exit 1"))),
    ));
    assert!(model.reduce(I::OpenReviewPressed).is_empty());
}

#[test]
fn the_payload_profile_name_falls_back_to_the_form() {
    let mut model = running();
    let mut blank = result(&CANDIDATES);
    blank.profile_name = "   ".to_owned();
    assert_eq!(model.reduce(finished(RUN, Some(Ok(blank)))).len(), 1);
    assert_eq!(
        model.review_payload().map(|p| p.profile_name),
        Some(NAME.to_owned())
    );
}

#[test]
fn the_final_executable_follows_the_result_and_the_stage_follows_it() {
    let mut model = reviewed();
    // The backend confirmed the first candidate; the stage still asks for
    // the confirmation.
    assert_eq!(
        model.field_text(InstallField::InstalledGameExecutablePath),
        CANDIDATES[0]
    );
    assert_eq!(
        model.field_text(InstallField::WorkingDirectory),
        "/pfx/drive_c/Game"
    );
    assert_eq!(model.review().candidates().len(), 2);
    assert!(model.review().candidates()[0].is_recommended);
    assert!(!model.review().candidates()[1].is_recommended);
    assert_eq!(
        candidate_label(&model.review().candidates()[0]),
        "Game.exe (recommended)"
    );
    assert_eq!(
        candidate_label(&model.review().candidates()[1]),
        "Launcher.exe"
    );
    assert_eq!(
        model.review().selected_candidate().map(|c| c.index),
        Some(0)
    );
    assert!(!model.review().is_dirty());
    assert!(model.review().can_save());
    assert_eq!(model.stage(), S::ReviewRequired);

    // Confirming the recommended candidate: ready to save.
    assert!(model.reduce(I::SelectCandidate { index: 0 }).is_empty());
    assert_eq!(model.stage(), S::ReadyToSave);
    assert_eq!(model.stage_label(), "Ready to save");
    assert_eq!(
        model.status_text(),
        "Final executable confirmed. The profile is ready for the later save handoff."
    );
    assert_eq!(
        model.hint_text(),
        "The install result is ready to hand off to the save flow in the next task."
    );

    // Choosing the other candidate changes the draft and the directory.
    assert!(model.reduce(I::SelectCandidate { index: 1 }).is_empty());
    assert_eq!(
        model.field_text(InstallField::InstalledGameExecutablePath),
        CANDIDATES[1]
    );
    assert_eq!(
        model.field_text(InstallField::WorkingDirectory),
        "/pfx/drive_c/Game"
    );
    assert!(model.review().is_dirty());
    assert_eq!(
        model.review().selected_candidate().map(|c| c.index),
        Some(1)
    );
    assert_eq!(model.stage(), S::ReadyToSave);

    // A candidate with a deeper path derives its own parent.
    let mut model = running();
    let mut deep = result(&["/pfx/drive_c/Program Files/Game/Bin/Game.exe"]);
    deep.working_directory = "/pfx/drive_c/Program Files/Game/Bin".to_owned();
    assert_eq!(model.reduce(finished(RUN, Some(Ok(deep)))).len(), 1);
    assert_eq!(
        model.field_text(InstallField::WorkingDirectory),
        "/pfx/drive_c/Program Files/Game/Bin"
    );

    // An unknown index changes nothing.
    assert!(model.reduce(I::SelectCandidate { index: 3 }).is_empty());
    assert_eq!(model.stage(), S::ReviewRequired);
}

#[test]
fn clearing_the_final_executable_returns_to_review_required() {
    let mut model = reviewed();
    assert!(model.reduce(I::SelectCandidate { index: 1 }).is_empty());
    assert_eq!(model.stage(), S::ReadyToSave);
    assert!(model
        .reduce(set(InstallField::InstalledGameExecutablePath, "  "))
        .is_empty());
    assert_eq!(model.stage(), S::ReviewRequired);
    assert!(!model.review().can_save());
    assert!(model.review().is_dirty());
    assert_eq!(model.review().selected_candidate(), None);
    assert_eq!(
        model.field_text(InstallField::WorkingDirectory),
        "/pfx/drive_c/Game",
        "a blank path keeps the directory"
    );
    // Typing a path that matches no candidate still confirms it.
    assert!(model
        .reduce(set(
            InstallField::InstalledGameExecutablePath,
            "/pfx/drive_c/Other/Play.exe"
        ))
        .is_empty());
    assert_eq!(model.stage(), S::ReadyToSave);
    assert_eq!(model.review().selected_candidate(), None);
    assert_eq!(
        model.field_text(InstallField::WorkingDirectory),
        "/pfx/drive_c/Other"
    );
}

#[test]
fn a_result_without_a_confirmation_needs_no_review() {
    let mut model = running();
    let mut direct = result(&CANDIDATES);
    direct.needs_executable_confirmation = false;
    assert_eq!(
        model.reduce(finished(RUN, Some(Ok(direct)))),
        vec![open_review(InstallReviewSource::InstallComplete)]
    );
    assert_eq!(model.stage(), S::ReadyToSave);
    // Clearing it still asks for one.
    assert!(model
        .reduce(set(InstallField::InstalledGameExecutablePath, ""))
        .is_empty());
    assert_eq!(model.stage(), S::ReviewRequired);
}

#[test]
fn typing_a_final_executable_before_the_install_derives_the_working_directory() {
    let mut model = InstallGameModel::new();
    assert!(model
        .reduce(set(
            InstallField::InstalledGameExecutablePath,
            " /pfx/drive_c/Game/Game.exe "
        ))
        .is_empty());
    assert_eq!(
        model.field_text(InstallField::InstalledGameExecutablePath),
        " /pfx/drive_c/Game/Game.exe ",
        "untrimmed, like every field"
    );
    assert_eq!(
        model.field_text(InstallField::WorkingDirectory),
        "/pfx/drive_c/Game"
    );
    assert_eq!(
        model.stage(),
        S::Idle,
        "nothing to confirm before an install"
    );
    assert_eq!(model.review().working_directory(), "/pfx/drive_c/Game");
    // A blank path keeps the directory; a bare name has no parent.
    assert!(model
        .reduce(set(InstallField::InstalledGameExecutablePath, ""))
        .is_empty());
    assert_eq!(
        model.field_text(InstallField::WorkingDirectory),
        "/pfx/drive_c/Game"
    );
    assert!(model
        .reduce(set(InstallField::InstalledGameExecutablePath, "Game.exe"))
        .is_empty());
    assert_eq!(model.field_text(InstallField::WorkingDirectory), "");
    // The working directory can be edited on its own, until the path changes.
    assert!(model
        .reduce(set(InstallField::WorkingDirectory, "/custom"))
        .is_empty());
    assert_eq!(model.review().working_directory(), "/custom");
    assert!(model
        .reduce(set(
            InstallField::InstalledGameExecutablePath,
            "/pfx/drive_c/Game/Game.exe"
        ))
        .is_empty());
    assert_eq!(
        model.field_text(InstallField::WorkingDirectory),
        "/pfx/drive_c/Game"
    );
    // The game executable is never a required field before the install.
    assert!(!model.required_fields().is_ready());
    assert!(model
        .required_fields()
        .fields()
        .iter()
        .all(|f| f.id != "game-executable-path" || f.is_satisfied));
}

#[test]
fn a_final_executable_error_is_cleared_by_an_edit() {
    let mut model = reviewed();
    let _ = model.reduce(I::StartConfirmed);
    assert!(model
        .reduce(I::Validated {
            generation: 2,
            outcome: V::Invalid(InstallValidationError::InstalledGameExecutablePathMissing),
        })
        .is_empty());
    assert_eq!(
        model.field_error(InstallField::InstalledGameExecutablePath),
        Some("The final game executable path does not exist.")
    );
    assert!(model
        .reduce(set(
            InstallField::InstalledGameExecutablePath,
            "/pfx/drive_c/Game/Game.exe"
        ))
        .is_empty());
    assert_eq!(
        model.field_error(InstallField::InstalledGameExecutablePath),
        None
    );
}

#[test]
fn retry_after_success_clears_the_review_and_opens_it_again() {
    let mut model = reviewed();
    assert!(model.reduce(I::StartConfirmed).len() == 1);
    assert_eq!(model.stage(), S::Preparing);
    assert_eq!(model.result(), None);
    assert!(!model.can_review());
    assert_eq!(model.review().candidates(), &[]);
    assert!(model.reduce(I::OpenReviewPressed).is_empty());
    assert_eq!(model.helper_log_path(), None);
    // The form keeps the confirmed executable for the retry.
    assert_eq!(
        model.field_text(InstallField::InstalledGameExecutablePath),
        CANDIDATES[0]
    );
    let _ = model.reduce(I::Validated {
        generation: 2,
        outcome: V::Passed,
    });
    let _ = model.reduce(I::StartFinished {
        generation: 2,
        result: started("install-2"),
    });
    assert_eq!(
        model.reduce(finished("install-2", Some(Ok(result(&CANDIDATES))))),
        vec![open_review(InstallReviewSource::InstallComplete)]
    );
    assert_eq!(model.stage(), S::ReviewRequired);
}
