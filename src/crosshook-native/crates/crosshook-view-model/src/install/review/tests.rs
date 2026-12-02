//! The review step's pure helpers against Classic
//! (`InstallReviewSummary.tsx`, `useInstallGame.ts`'s `parentDirectory` and
//! `createCandidateOptions`), and the result-into-draft merge against
//! `mergeInstallGameResultIntoDraft.ts` (`app` feature).

use super::*;

fn paths(list: &[&str]) -> Vec<String> {
    list.iter().map(|p| (*p).to_owned()).collect()
}

#[test]
fn the_first_candidate_is_the_recommended_one() {
    let candidates = candidates_from_paths(&paths(&["/p/a.exe", "/p/b.exe"]));
    assert_eq!(candidates.len(), 2);
    assert_eq!(candidates[0].index, 0);
    assert!(candidates[0].is_recommended);
    assert_eq!(candidates[1].index, 1);
    assert!(!candidates[1].is_recommended);
    assert_eq!(candidates[0].path, "/p/a.exe");
    assert!(candidates_from_paths(&[]).is_empty());
    assert_eq!(candidate_label(&candidates[0]), "a.exe (recommended)");
    assert_eq!(candidate_label(&candidates[1]), "b.exe");
}

#[test]
fn file_names_follow_classic() {
    let cases = [
        ("/pfx/Game.exe", "x", "Game.exe"),
        ("C:\\Games\\Game.exe", "x", "Game.exe"),
        ("  Game.exe  ", "x", "Game.exe"),
        ("Game.exe", "x", "Game.exe"),
        ("", "x", "x"),
        ("   ", "x", "x"),
        ("/pfx/", "x", "/pfx/"),
        ("/", "x", "/"),
        ("C:\\Games\\", "x", "C:\\Games\\"),
    ];
    for (path, fallback, expected) in cases {
        assert_eq!(file_name_from_path(path, fallback), expected, "{path:?}");
    }
}

#[test]
fn parent_directories_follow_classic() {
    let cases = [
        ("/pfx/drive_c/Game/Game.exe", "/pfx/drive_c/Game"),
        ("C:\\Games\\Game.exe", "C:\\Games"),
        ("\\\\server\\share\\game.exe", "\\\\server\\share"),
        ("  /a/b  ", "/a"),
        ("/a/b/", "/a/b"),
        ("/a/b", "/a"),
        // Classic returns "" for a root-level path, a bare name and blank input.
        ("/game.exe", ""),
        ("Game.exe", ""),
        ("\\game.exe", ""),
        ("", ""),
        ("   ", ""),
    ];
    for (path, expected) in cases {
        assert_eq!(parent_directory(path), expected, "{path:?}");
    }
}

#[test]
fn setting_the_executable_derives_the_working_directory() {
    let mut draft = ReviewDraft::default();
    draft.set_executable_path("/pfx/drive_c/Game/Game.exe");
    assert_eq!(draft.executable_path, "/pfx/drive_c/Game/Game.exe");
    assert_eq!(draft.working_directory, "/pfx/drive_c/Game");
    // A blank path keeps the directory; the path is stored untrimmed.
    draft.set_executable_path("  ");
    assert_eq!(draft.executable_path, "  ");
    assert_eq!(draft.working_directory, "/pfx/drive_c/Game");
    draft.set_executable_path(" C:\\Games\\Play.exe ");
    assert_eq!(draft.working_directory, "C:\\Games");
}

#[test]
fn an_empty_review_is_clean_and_cannot_be_saved() {
    let review = InstallReview::empty();
    assert_eq!(review.draft(), &ReviewDraft::default());
    assert_eq!(review.produced(), &ReviewDraft::default());
    assert_eq!(review.candidates(), &[]);
    assert!(!review.is_dirty());
    assert!(!review.can_save());
    assert_eq!(review.selected_candidate(), None);
    assert_eq!(review.field_error(), None);
}

#[test]
fn a_review_starts_from_what_the_install_produced() {
    let review = InstallReview::new(
        "/pfx/Game.exe",
        "/pfx",
        &paths(&["/pfx/Game.exe", "/pfx/Launcher.exe"]),
    );
    assert_eq!(review.executable_path(), "/pfx/Game.exe");
    assert_eq!(review.working_directory(), "/pfx");
    assert_eq!(review.produced().executable_path, "/pfx/Game.exe");
    assert!(!review.is_dirty(), "the draft is the produced profile");
    assert!(review.can_save());
    assert_eq!(review.selected_candidate().map(|c| c.index), Some(0));
}

#[test]
fn edits_are_dirty_until_they_match_what_was_produced() {
    let mut review = InstallReview::new(
        "/pfx/Game.exe",
        "/pfx",
        &paths(&["/pfx/Game.exe", "/Other/Setup.exe"]),
    );
    // Selecting the other candidate.
    assert!(review.select_candidate(1));
    assert_eq!(review.executable_path(), "/Other/Setup.exe");
    assert_eq!(review.working_directory(), "/Other");
    assert!(review.is_dirty());
    assert_eq!(review.selected_candidate().map(|c| c.index), Some(1));
    assert!(review.can_save());
    // Back to the produced values: clean again.
    assert!(review.select_candidate(0));
    assert!(!review.is_dirty());
    // A derived directory that differs from the produced one is dirty.
    let mut review = InstallReview::new("/pfx/Game.exe", "", &paths(&["/pfx/Game.exe"]));
    assert!(!review.is_dirty());
    review.set_executable_path("/pfx/Game.exe");
    assert_eq!(review.working_directory(), "/pfx");
    assert!(review.is_dirty());
    // An unknown index changes nothing.
    assert!(!review.select_candidate(7));
    assert_eq!(review.executable_path(), "/pfx/Game.exe");
    // Clearing the path keeps the directory and makes the profile unsavable.
    review.set_executable_path("");
    assert_eq!(review.working_directory(), "/pfx");
    assert!(!review.can_save());
    assert!(review.is_dirty());
    review.set_working_directory("/elsewhere");
    assert_eq!(review.working_directory(), "/elsewhere");
}

#[test]
fn the_field_error_is_shown_and_cleared_by_the_next_edit() {
    let mut review = InstallReview::new("/pfx/Game.exe", "/pfx", &paths(&["/pfx/Game.exe"]));
    review.set_field_error(Some(
        "The final game executable path does not exist.".to_owned(),
    ));
    assert_eq!(
        review.field_error(),
        Some("The final game executable path does not exist.")
    );
    review.set_executable_path("/pfx/Other.exe");
    assert_eq!(review.field_error(), None);
    review.set_field_error(Some("again".to_owned()));
    assert!(review.select_candidate(0));
    assert_eq!(review.field_error(), None);
}

#[cfg(feature = "app")]
mod merge;
