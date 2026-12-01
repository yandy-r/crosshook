//! `EditorIntent::Persisted`: an autosave's result replaces the draft only
//! when nothing was edited since its snapshot, and never touches another
//! profile.

use super::*;

fn persisted(name: &str, saved: ProfileDraft, loaded_draft: ProfileDraft, base: u8) -> Intent {
    Intent::Persisted {
        name: name.to_owned(),
        saved: Box::new(saved),
        loaded: Box::new(LoadedProfile {
            name: Some(name.to_owned()),
            base,
            draft: loaded_draft,
        }),
    }
}

#[test]
fn an_unchanged_draft_adopts_the_normalized_profile() {
    let mut editor = opened();
    editor.reduce(text(ProfileField::GameName, "Alpha Game  "));
    let saved = editor.draft().clone();
    let mut normalized = saved.clone();
    normalized.identity.game_name = "Alpha Game".to_owned();

    assert!(editor
        .reduce(persisted("Alpha", saved, normalized.clone(), 9))
        .is_empty());

    assert_eq!(editor.draft(), &normalized);
    assert!(!editor.is_dirty());
    assert_eq!(editor.base(), Some(&9));
}

#[test]
fn edits_after_the_snapshot_stay_dirty_against_the_written_profile() {
    let mut editor = opened();
    editor.reduce(text(ProfileField::GameName, "First"));
    let saved = editor.draft().clone();
    editor.reduce(text(ProfileField::ExecutablePath, "/games/alpha/new.exe"));

    editor.reduce(persisted("Alpha", saved.clone(), saved, 9));

    assert_eq!(editor.draft().identity.game_name, "First");
    assert_eq!(
        editor.draft().identity.executable_path,
        "/games/alpha/new.exe"
    );
    assert!(editor.is_dirty());
    assert_eq!(editor.base(), Some(&9));
}

#[test]
fn a_result_for_another_profile_is_ignored() {
    let mut editor = opened();
    editor.reduce(text(ProfileField::GameName, "Edited"));
    let before = editor.draft().clone();

    editor.reduce(persisted("Beta", before.clone(), saved_draft(), 9));

    assert_eq!(editor.draft(), &before);
    assert_eq!(editor.base(), Some(&7));
}

#[test]
fn draft_errors_report_without_showing_anything() {
    let mut editor = opened();
    editor.reduce(text(ProfileField::GameName, ""));
    editor.reduce(text(ProfileField::ExecutablePath, ""));

    assert!(!editor.draft_errors().is_empty());
    assert!(editor.take_signals().is_empty());
}
