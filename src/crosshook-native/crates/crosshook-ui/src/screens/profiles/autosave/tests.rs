//! [`AutosaveDriver`] sequences: debounce coalescing, the YAN-1987 Classic
//! data-loss sequence, edits during a write, failure and retry, external
//! changes and conflicts. The backend profile is a [`ProfileDraft`] (the
//! revision of a draft is its `Debug` text), so tests need no app.

use crosshook_view_model::profile::autosave::{AutosaveTone, ConflictResolution};
use crosshook_view_model::ServiceErrorKind;

use super::*;

mod covered;

type Driver = AutosaveDriver<ProfileDraft>;

fn rev(draft: &ProfileDraft) -> RevisionHash {
    RevisionHash::new(format!("{:?}", draft.identity))
}

fn driver() -> Driver {
    AutosaveDriver::new(Revisions {
        draft: |_, draft| rev(draft),
        loaded: rev,
    })
}

fn at(ms: u64) -> AutosaveInstant {
    AutosaveInstant::from_millis(ms)
}

/// A minimal editor: a saved profile `Alpha` whose base is a draft.
#[derive(Clone)]
struct Editor {
    ready: bool,
    name: Option<String>,
    base: ProfileDraft,
    draft: ProfileDraft,
}

impl Editor {
    fn alpha() -> Self {
        let mut base = ProfileDraft::default();
        base.identity.name = "Alpha".to_owned();
        base.identity.game_name = "Alpha".to_owned();
        base.identity.executable_path = "/g/alpha.exe".to_owned();
        Self {
            ready: true,
            name: Some("Alpha".to_owned()),
            draft: base.clone(),
            base,
        }
    }

    fn snap(&self) -> EditorSnapshot<'_, ProfileDraft> {
        EditorSnapshot {
            ready: self.ready,
            name: self.name.as_deref(),
            base: Some(&self.base),
            draft: &self.draft,
            method: LaunchMethod::ProtonRun,
        }
    }

    fn type_game(&mut self, text: &str) {
        self.draft.identity.game_name = text.to_owned();
    }

    /// The editor's `Persisted` handling for a write of `saved`.
    fn persisted(&mut self, saved: &ProfileDraft) {
        self.base = saved.clone();
        if &self.draft == saved {
            self.draft = saved.clone();
        }
    }
}

/// A driver that has seen `editor` load.
fn loaded(editor: &Editor) -> Driver {
    let mut driver = driver();
    let step = driver.observe(editor.snap(), at(0));
    assert!(step.saves.is_empty());
    assert_eq!(step.timer, None);
    driver
}

fn edit(driver: &mut Driver, editor: &mut Editor, text: &str, now: u64) -> Step<ProfileDraft> {
    editor.type_game(text);
    driver.observe(editor.snap(), at(now))
}

/// Commits `save` as the app would (revision of what was written) and
/// applies `Persisted` to `editor`.
fn commit(
    driver: &mut Driver,
    editor: &mut Editor,
    save: &SaveCommand<ProfileDraft>,
    now: u64,
) -> Step<ProfileDraft> {
    let (written, step) = driver.committed(save.id, rev(&save.draft), editor.snap(), at(now));
    let (name, draft) = written.expect("the write is current");
    assert_eq!(name, "Alpha");
    editor.persisted(&draft);
    let observed = driver.observe(editor.snap(), at(now));
    assert!(
        observed.saves.is_empty(),
        "adopting the write saves nothing"
    );
    step
}

#[test]
fn a_burst_of_edits_writes_once_after_the_debounce_with_the_last_draft() {
    let mut editor = Editor::alpha();
    let mut driver = loaded(&editor);

    assert_eq!(edit(&mut driver, &mut editor, "A", 0).timer, Some(at(350)));
    assert_eq!(
        edit(&mut driver, &mut editor, "Al", 100).timer,
        Some(at(450))
    );
    let step = edit(&mut driver, &mut editor, "Alp", 200);
    assert_eq!(step.timer, Some(at(550)));
    assert!(step.saves.is_empty());
    assert_eq!(step.status.map(|s| s.tone), None);

    assert!(driver.tick(editor.snap(), at(450)).saves.is_empty());
    let step = driver.tick(editor.snap(), at(550));
    assert_eq!(step.saves.len(), 1);
    assert_eq!(step.saves[0].draft.identity.game_name, "Alp");
    assert_eq!(step.saves[0].expected, Some(rev(&Editor::alpha().draft)));
    assert!(!step.saves[0].keep_mine);
}

/// YAN-1987: Classic stopped saving after the first autosave while showing
/// "Profile saved". Edit, save, edit again: the second edit must be written.
#[test]
fn edits_after_the_first_save_are_written_too() {
    let mut editor = Editor::alpha();
    let mut driver = loaded(&editor);

    edit(&mut driver, &mut editor, "First", 0);
    let first = driver.tick(editor.snap(), at(350)).saves.remove(0);
    let step = commit(&mut driver, &mut editor, &first, 360);
    assert_eq!(step.status.map(|s| s.label), Some("Profile saved"));

    let step = edit(&mut driver, &mut editor, "Second", 400);
    assert_eq!(step.timer, Some(at(750)));
    assert_eq!(driver.status().tone, AutosaveTone::Saving);
    let second = driver.tick(editor.snap(), at(750)).saves.remove(0);
    assert_eq!(second.draft.identity.game_name, "Second");
    assert_eq!(second.expected, Some(rev(&first.draft)));
    commit(&mut driver, &mut editor, &second, 760);
    assert!(!driver.has_unsaved());
}

#[test]
fn edits_made_while_a_write_runs_are_written_after_it() {
    let mut editor = Editor::alpha();
    let mut driver = loaded(&editor);
    edit(&mut driver, &mut editor, "One", 0);
    let first = driver.tick(editor.snap(), at(350)).saves.remove(0);

    edit(&mut driver, &mut editor, "Two", 360);
    assert!(driver.has_unsaved());
    let step = commit(&mut driver, &mut editor, &first, 800);

    // The second edit was due at 710: it goes out as soon as the first lands.
    assert_eq!(step.saves.len(), 1);
    assert_eq!(step.saves[0].draft.identity.game_name, "Two");
    assert_eq!(editor.draft.identity.game_name, "Two", "the draft is kept");
}

#[test]
fn a_failed_write_keeps_the_draft_and_retries_until_it_lands() {
    let mut editor = Editor::alpha();
    let mut driver = loaded(&editor);
    edit(&mut driver, &mut editor, "Edited", 0);
    let save = driver.tick(editor.snap(), at(350)).saves.remove(0);

    let step = driver.failed(
        save.id,
        ServiceError::new(ServiceErrorKind::Io, "disk full"),
        editor.snap(),
        at(400),
    );
    let status = step.status.expect("error status");
    assert_eq!(status.tone, AutosaveTone::Error);
    assert_eq!(status.detail.as_deref(), Some("disk full"));
    assert_eq!(step.timer, Some(at(1_400)), "retried after a backoff");
    assert!(driver.has_unsaved());

    let retry = driver.tick(editor.snap(), at(1_400)).saves.remove(0);
    assert_eq!(retry.draft.identity.game_name, "Edited");
    let step = commit(&mut driver, &mut editor, &retry, 1_410);
    assert_eq!(step.status.map(|s| s.tone), Some(AutosaveTone::Success));
}

#[test]
fn a_rejected_write_waits_for_the_retry_button() {
    let mut editor = Editor::alpha();
    let mut driver = loaded(&editor);
    edit(&mut driver, &mut editor, "Edited", 0);
    let save = driver.tick(editor.snap(), at(350)).saves.remove(0);
    let step = driver.failed(
        save.id,
        ServiceError::validation("runtime.steam_app_id", "bad id"),
        editor.snap(),
        at(400),
    );
    assert_eq!(step.timer, None, "no automatic retry, no idle timer");

    let retry = driver.retry(editor.snap(), at(5_000)).saves.remove(0);
    assert_eq!(retry.draft.identity.game_name, "Edited");
}

#[test]
fn the_saved_chip_fades_and_then_nothing_is_scheduled() {
    let mut editor = Editor::alpha();
    let mut driver = loaded(&editor);
    edit(&mut driver, &mut editor, "Edited", 0);
    let save = driver.tick(editor.snap(), at(350)).saves.remove(0);
    let step = commit(&mut driver, &mut editor, &save, 360);
    assert_eq!(step.timer, Some(at(3_360)));

    let step = driver.tick(editor.snap(), at(3_360));
    assert_eq!(step.status.map(|s| s.tone), Some(AutosaveTone::Idle));
    assert_eq!(step.timer, None);
}

#[test]
fn typing_back_to_the_saved_value_writes_nothing() {
    let mut editor = Editor::alpha();
    let mut driver = loaded(&editor);
    edit(&mut driver, &mut editor, "Changed", 0);
    let step = edit(&mut driver, &mut editor, "Alpha", 100);
    assert_eq!(step.timer, None);
    assert!(!driver.has_unsaved());
}

#[test]
fn our_own_change_event_before_the_reply_is_not_a_conflict() {
    let mut editor = Editor::alpha();
    let mut driver = loaded(&editor);
    edit(&mut driver, &mut editor, "Mine", 0);
    let save = driver.tick(editor.snap(), at(350)).saves.remove(0);

    let echo = ExternalChange {
        profile_name: Some("Alpha".to_owned()),
        reason: ProfileChangeKind::Saved,
        revision: Some(rev(&save.draft)),
        origin_save_id: Some(save.id),
    };
    let step = driver.external(echo, editor.snap(), at(355));
    assert_eq!(step.conflict, None);
    assert_eq!(step.reload, None);
    commit(&mut driver, &mut editor, &save, 360);
    assert!(!driver.has_unsaved());
}

fn theirs(game: &str) -> ExternalChange {
    let mut draft = Editor::alpha().draft;
    draft.identity.game_name = game.to_owned();
    ExternalChange {
        profile_name: Some("Alpha".to_owned()),
        reason: ProfileChangeKind::Saved,
        revision: Some(rev(&draft)),
        origin_save_id: None,
    }
}

#[test]
fn an_outside_change_while_clean_reloads_the_profile() {
    let editor = Editor::alpha();
    let mut driver = loaded(&editor);
    let step = driver.external(theirs("Theirs"), editor.snap(), at(10));
    assert_eq!(step.reload.as_deref(), Some("Alpha"));
    assert_eq!(step.conflict, None);
}

#[test]
fn an_outside_change_while_dirty_is_a_conflict_and_keep_mine_writes_over_it() {
    let mut editor = Editor::alpha();
    let mut driver = loaded(&editor);
    edit(&mut driver, &mut editor, "Mine", 0);

    let step = driver.external(theirs("Theirs"), editor.snap(), at(100));
    let conflict = step.conflict.expect("conflict");
    assert_eq!(conflict.profile_name, "Alpha");
    assert_eq!(step.timer, None, "nothing saves while in conflict");
    assert!(driver.tick(editor.snap(), at(400)).saves.is_empty());

    let step = driver.resolve(ConflictResolution::KeepMine, editor.snap(), at(500));
    let save = &step.saves[0];
    assert!(save.keep_mine);
    assert_eq!(save.draft.identity.game_name, "Mine");
    assert_eq!(driver.conflict(), None);
}

#[test]
fn reload_from_disk_discards_local_edits() {
    let mut editor = Editor::alpha();
    let mut driver = loaded(&editor);
    edit(&mut driver, &mut editor, "Mine", 0);
    driver.external(theirs("Theirs"), editor.snap(), at(100));

    let step = driver.resolve(ConflictResolution::ReloadTheirs, editor.snap(), at(200));
    assert_eq!(step.reload.as_deref(), Some("Alpha"));

    // The editor reloads: loading, then ready with the file's values.
    editor.ready = false;
    driver.observe(editor.snap(), at(210));
    editor.ready = true;
    editor.base.identity.game_name = "Theirs".to_owned();
    editor.draft = editor.base.clone();
    let step = driver.observe(editor.snap(), at(220));
    assert!(step.saves.is_empty());
    assert!(!driver.has_unsaved());
    assert_eq!(driver.status().tone, AutosaveTone::Idle);
}

#[test]
fn a_file_changed_outside_crosshook_refuses_the_write_and_raises_a_conflict() {
    let mut editor = Editor::alpha();
    let mut driver = loaded(&editor);
    edit(&mut driver, &mut editor, "Mine", 0);
    let save = driver.tick(editor.snap(), at(350)).saves.remove(0);

    let step = driver.changed_on_disk(
        save.id,
        RevisionHash::new("someone else"),
        editor.snap(),
        at(360),
    );
    assert!(step.conflict.is_some());
    assert!(!driver.is_saving());
    assert!(driver.has_unsaved(), "the draft is kept");

    let step = driver.resolve(ConflictResolution::KeepMine, editor.snap(), at(400));
    assert!(step.saves[0].keep_mine);
}

#[test]
fn flush_writes_at_once_without_waiting_for_the_debounce() {
    let mut editor = Editor::alpha();
    let mut driver = loaded(&editor);
    edit(&mut driver, &mut editor, "Now", 0);
    let step = driver.flush(editor.snap(), at(10));
    assert_eq!(step.saves.len(), 1);
    assert_eq!(step.saves[0].draft.identity.game_name, "Now");
}

#[test]
fn switching_profiles_starts_clean_and_a_late_reply_is_ignored() {
    let mut editor = Editor::alpha();
    let mut driver = loaded(&editor);
    edit(&mut driver, &mut editor, "Mine", 0);
    let save = driver.flush(editor.snap(), at(10)).saves.remove(0);

    let mut beta = Editor::alpha();
    beta.name = Some("Beta".to_owned());
    beta.base.identity.name = "Beta".to_owned();
    beta.draft = beta.base.clone();
    let step = driver.observe(beta.snap(), at(20));
    assert!(step.saves.is_empty());
    assert!(!driver.has_unsaved());

    let (written, _) = driver.committed(save.id, rev(&save.draft), beta.snap(), at(30));
    assert_eq!(written, None, "Beta never adopts Alpha's write");
}

#[test]
fn a_new_profile_never_autosaves() {
    let mut editor = Editor::alpha();
    editor.name = None;
    let mut driver = loaded(&editor);
    let step = edit(&mut driver, &mut editor, "Draft", 0);
    assert_eq!(step.timer, None);
    assert!(driver.flush(editor.snap(), at(10)).saves.is_empty());
}

#[test]
fn a_new_profile_starts_autosaving_only_after_its_first_save_is_re_read() {
    let mut editor = Editor::alpha();
    editor.name = None;
    let mut driver = loaded(&editor);
    edit(&mut driver, &mut editor, "Typed", 0);

    // The first save lands: the editor names it; the base is still empty.
    editor.name = Some("Alpha".to_owned());
    let step = driver.observe(editor.snap(), at(10));
    assert!(step.saves.is_empty());
    assert!(driver.awaiting_first_reload());

    // The re-read replaces the base; an edit made meanwhile is kept dirty.
    editor.base = editor.draft.clone();
    editor.draft.identity.game_name = "Typed more".to_owned();
    let step = driver.observe(editor.snap(), at(20));
    assert!(!driver.awaiting_first_reload());
    assert_eq!(step.timer, Some(at(370)));
    let save = driver.tick(editor.snap(), at(370)).saves.remove(0);
    assert_eq!(save.draft.identity.game_name, "Typed more");
    assert_eq!(save.expected, Some(rev(&editor.base)));
}

#[test]
fn changes_during_a_keep_mine_write_wait_for_its_result() {
    let mut editor = Editor::alpha();
    let mut driver = loaded(&editor);
    edit(&mut driver, &mut editor, "Mine", 0);
    driver.external(theirs("Theirs"), editor.snap(), at(100));
    let save = driver
        .resolve(ConflictResolution::KeepMine, editor.snap(), at(200))
        .saves
        .remove(0);

    // The merged write's own echo (a revision the machine never saw)
    // arrives first: it waits.
    let mut merged = save.draft.clone();
    merged.identity.executable_path = "/theirs.exe".to_owned();
    let echo = ExternalChange {
        profile_name: Some("Alpha".to_owned()),
        reason: ProfileChangeKind::Saved,
        revision: Some(rev(&merged)),
        origin_save_id: Some(save.id),
    };
    let step = driver.external(echo, editor.snap(), at(210));
    assert_eq!(step.conflict, None);

    let (_, step) = driver.committed(save.id, rev(&merged), editor.snap(), at(220));
    assert_eq!(step.conflict, None, "the replayed echo is recognised");
    assert_eq!(driver.conflict(), None);
}

#[test]
fn a_failed_keep_mine_write_retries_as_keep_mine() {
    let mut editor = Editor::alpha();
    let mut driver = loaded(&editor);
    edit(&mut driver, &mut editor, "Mine", 0);
    driver.external(theirs("Theirs"), editor.snap(), at(100));
    let save = driver
        .resolve(ConflictResolution::KeepMine, editor.snap(), at(200))
        .saves
        .remove(0);
    driver.failed(
        save.id,
        ServiceError::new(ServiceErrorKind::Io, "busy"),
        editor.snap(),
        at(210),
    );
    let retry = driver.retry(editor.snap(), at(300)).saves.remove(0);
    assert!(retry.keep_mine);
}

#[test]
fn keep_mine_after_an_outside_rename_adopts_the_new_name_without_a_new_conflict() {
    let mut editor = Editor::alpha();
    let mut driver = loaded(&editor);
    edit(&mut driver, &mut editor, "Mine", 0);
    let renamed = ExternalChange {
        profile_name: Some("Beta".to_owned()),
        reason: ProfileChangeKind::Renamed {
            from: "Alpha".to_owned(),
        },
        revision: Some(rev(&Editor::alpha().draft)),
        origin_save_id: None,
    };
    assert!(driver
        .external(renamed, editor.snap(), at(100))
        .conflict
        .is_some());
    let save = driver
        .resolve(ConflictResolution::KeepMine, editor.snap(), at(200))
        .saves
        .remove(0);
    assert_eq!(save.name, "Beta");

    // The editor adopts the write and takes the new name (`Persisted`).
    let write = driver.in_flight(save.id).expect("current");
    assert_eq!(write.renamed_from.as_deref(), Some("Alpha"));
    driver.follow_rename("Beta");
    editor.name = Some("Beta".to_owned());
    editor.base = save.draft.clone();
    editor.base.identity.name = "Beta".to_owned();
    editor.draft = editor.base.clone();
    let step = driver.observe(editor.snap(), at(210));
    assert_eq!(step.conflict, None);
    assert!(driver.is_saving(), "the write is still tracked");

    let (_, step) = driver.committed(save.id, rev(&editor.draft), editor.snap(), at(220));
    assert_eq!(step.conflict, None);
    assert_eq!(driver.conflict(), None);
    assert!(!driver.has_unsaved());
}

#[test]
fn a_failed_keep_mine_write_after_an_outside_rename_stays_unsaved() {
    let mut editor = Editor::alpha();
    let mut driver = loaded(&editor);
    edit(&mut driver, &mut editor, "Mine", 0);
    let renamed = ExternalChange {
        profile_name: Some("Beta".to_owned()),
        reason: ProfileChangeKind::Renamed {
            from: "Alpha".to_owned(),
        },
        revision: Some(rev(&Editor::alpha().draft)),
        origin_save_id: None,
    };
    driver.external(renamed, editor.snap(), at(100));
    let save = driver
        .resolve(ConflictResolution::KeepMine, editor.snap(), at(200))
        .saves
        .remove(0);

    // Switching sections re-observes the editor, still named Alpha.
    let step = driver.observe(editor.snap(), at(205));
    assert!(step.saves.is_empty());
    assert!(driver.is_saving(), "the write is still tracked");

    driver.failed(
        save.id,
        ServiceError::new(ServiceErrorKind::Io, "busy"),
        editor.snap(),
        at(210),
    );
    assert!(driver.has_unsaved());
    assert_eq!(driver.status().tone, AutosaveTone::Error);
    let retry = driver.retry(editor.snap(), at(300)).saves.remove(0);
    assert_eq!(retry.name, "Beta");
    assert!(retry.keep_mine);
}
