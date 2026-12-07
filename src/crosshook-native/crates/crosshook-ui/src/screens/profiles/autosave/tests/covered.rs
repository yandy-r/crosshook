//! YAN-2825: a change held behind a "Keep my changes" write that its merge
//! already covers raises no second conflict; a later one still does.

use super::*;

/// Raises a conflict, runs "Keep my changes", types again while it runs and
/// feeds `during` (given the merge's id and the revision it leaves). Returns
/// the step of the merge landing.
fn keep_mine_with_a_pending_edit(
    during: impl FnOnce(SaveId, &RevisionHash) -> Vec<ExternalChange>,
) -> (Driver, Step<ProfileDraft>) {
    let mut editor = Editor::alpha();
    let mut driver = loaded(&editor);
    edit(&mut driver, &mut editor, "Mine", 0);
    driver.external(theirs("Theirs"), editor.snap(), at(100));
    let save = driver
        .resolve(ConflictResolution::KeepMine, editor.snap(), at(200))
        .saves
        .remove(0);
    let mut merged = save.draft.clone();
    merged.identity.executable_path = "/theirs.exe".to_owned();
    let merged = rev(&merged);
    edit(&mut driver, &mut editor, "Mine again", 210);
    for change in during(save.id, &merged) {
        driver.external(change, editor.snap(), at(220));
    }
    let (_, step) = driver.committed(save.id, merged, editor.snap(), at(230));
    (driver, step)
}

fn echo(id: SaveId, merged: &RevisionHash) -> ExternalChange {
    ExternalChange {
        origin_save_id: Some(id),
        revision: Some(merged.clone()),
        ..theirs("Merged")
    }
}

#[test]
fn a_change_the_merge_covers_raises_no_second_conflict() {
    let (driver, step) =
        keep_mine_with_a_pending_edit(|id, merged| vec![theirs("Before"), echo(id, merged)]);
    assert_eq!(step.conflict, None);
    assert_eq!(driver.conflict(), None);
    assert!(step.reload.is_none());
}

#[test]
fn a_change_after_the_merge_still_conflicts() {
    let (driver, step) = keep_mine_with_a_pending_edit(|id, merged| {
        vec![theirs("Before"), echo(id, merged), theirs("After")]
    });
    assert!(step.conflict.is_some());
    assert!(driver.conflict().is_some());
}
