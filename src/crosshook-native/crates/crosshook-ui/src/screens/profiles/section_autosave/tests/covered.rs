//! YAN-2825: bus changes held behind a "Keep my changes" write that its
//! merge already covers raise no second conflict; later ones still do.

use super::*;

/// Raises a conflict, then runs "Keep my changes" while the user edits again
/// and `during` feeds bus changes (given the merge's id). Returns the host
/// once the merge landed and the held changes were replayed.
fn keep_mine_with_a_pending_edit(
    cx: &mut TestAppContext,
    during: impl FnOnce(SaveId) -> Vec<ExternalChange>,
) -> (Entity<Host>, Rc<RefCell<Backend>>) {
    let (host, backend) = host(cx);
    backend.borrow_mut().behaviour = Behaviour::Changed;
    host.update(cx, |host, cx| host.load("r1", cx));
    edit_and_flush(&host, cx, "r2");
    assert!(
        read(&host, cx, |h| h.conflict),
        "the refused write conflicts"
    );
    backend.borrow_mut().behaviour = Behaviour::Commit;
    host.update(cx, |host, cx| {
        host.section_resolve(true, cx);
        let id = host.backend.borrow().saves.last().expect("the merge").id;
        host.section_edited(AutosaveSection::Environment, rev("r3"), cx);
        for change in during(id) {
            host.section_external(change, cx);
        }
    });
    cx.run_until_parked();
    (host, backend)
}

/// YAN-2825: a foreign save delivered before the merge's echo landed before
/// the merge read the file, so the merge already holds it.
#[gpui::test]
fn a_change_the_merge_covers_raises_no_second_conflict(cx: &mut TestAppContext) {
    for with_echo in [true, false] {
        let (host, backend) = keep_mine_with_a_pending_edit(cx, |id| {
            let mut changes = vec![change("foreign")];
            if with_echo {
                changes.push(own_echo(id));
            }
            changes
        });
        assert!(!read(&host, cx, |h| h.conflict), "echo first: {with_echo}");
        assert!(read(&host, cx, |h| h.reloads.is_empty()));
        // The edit typed during the merge is still written, over the merged file.
        advance(cx, DEBOUNCE);
        let started = saves(&backend);
        let last = started.last().expect("the pending edit writes");
        assert!(!last.keep_mine);
        assert_eq!(last.expected, Some(rev("committed")));
        assert!(!read(&host, cx, |h| h.autosave.has_unsaved()));
    }
}

/// A competing save after the merge still raises the conflict, even when an
/// earlier, covered one is skipped.
#[gpui::test]
fn a_change_after_the_merge_still_conflicts(cx: &mut TestAppContext) {
    let (host, _) = keep_mine_with_a_pending_edit(cx, |id| {
        vec![change("foreign"), own_echo(id), change("later")]
    });
    assert!(read(&host, cx, |h| h.conflict));
    assert!(
        read(&host, cx, |h| h.autosave.has_unsaved()),
        "the edit is kept"
    );
}

/// A delete is never covered: its recovery path is unchanged.
#[gpui::test]
fn a_delete_held_behind_the_merge_still_conflicts(cx: &mut TestAppContext) {
    let (host, _) = keep_mine_with_a_pending_edit(cx, |_| {
        vec![ExternalChange {
            reason: ProfileChangeKind::Deleted,
            revision: None,
            ..change("gone")
        }]
    });
    assert!(read(&host, cx, |h| h.conflict));
}

/// A second "Keep my changes" skips only what its own merge covers.
#[gpui::test]
fn a_repeated_keep_mine_skips_only_its_own_covered_changes(cx: &mut TestAppContext) {
    let (host, backend) =
        keep_mine_with_a_pending_edit(cx, |id| vec![own_echo(id), change("later")]);
    assert!(
        read(&host, cx, |h| h.conflict),
        "later landed after the first merge"
    );
    host.update(cx, |host, cx| {
        host.section_resolve(true, cx);
        let id = host.backend.borrow().saves.last().expect("the merge").id;
        host.section_edited(AutosaveSection::Environment, rev("r4"), cx);
        host.section_external(change("foreign-2"), cx);
        host.section_external(own_echo(id), cx);
    });
    cx.run_until_parked();
    assert!(!read(&host, cx, |h| h.conflict));
    let keep_mine = saves(&backend).iter().filter(|s| s.keep_mine).count();
    assert_eq!(keep_mine, 2);
}
