//! The runner on a fake host: the timer, the writes, the conflict flag and the settle
//! waiters, driven by the test clock.

use std::cell::RefCell;
use std::future::ready;
use std::rc::Rc;
use std::time::Duration;

use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::profile::autosave::{
    AutosavePolicy, AutosaveScope, AutosaveSection, AutosaveTone, ExternalChange,
    ProfileChangeKind, RevisionHash, SaveId,
};
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use gpui::{AppContext as _, Context, Entity, TestAppContext};

use super::{SectionAutosave, SectionAutosaveHost, SectionSave};
use crate::bridge::call;

mod covered;

const NAME: &str = "alpha";
/// The Environment section's blur debounce (Classic's 400 ms).
const DEBOUNCE: Duration = Duration::from_millis(400);
const SAVED_HOLD: Duration = Duration::from_secs(3);

/// What the fake write does next.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Behaviour {
    #[default]
    Commit,
    Changed,
    Fail,
}

enum Outcome {
    Committed,
    Changed,
    Failed,
}

/// One write the fake started.
#[derive(Clone, PartialEq, Eq)]
struct Started {
    id: SaveId,
    profile: String,
    expected: Option<RevisionHash>,
    keep_mine: bool,
}

#[derive(Default)]
struct Backend {
    saves: Vec<Started>,
    behaviour: Behaviour,
}

/// A view with one autosaved section and no draft of its own.
struct Host {
    autosave: SectionAutosave,
    profile: Option<String>,
    conflict: bool,
    reloads: Vec<String>,
    settled: Vec<bool>,
    backend: Rc<RefCell<Backend>>,
}

impl SectionAutosaveHost for Host {
    fn autosave(&mut self) -> &mut SectionAutosave {
        &mut self.autosave
    }

    fn autosave_profile(&self) -> Option<&str> {
        self.profile.as_deref()
    }

    fn set_section_conflict(&mut self, conflict: bool, _: &mut Context<Self>) {
        self.conflict = conflict;
    }

    fn save_section(&mut self, save: SectionSave, cx: &mut Context<Self>) {
        let outcome = match self.backend.borrow().behaviour {
            Behaviour::Commit => Outcome::Committed,
            Behaviour::Changed => Outcome::Changed,
            Behaviour::Fail => Outcome::Failed,
        };
        self.backend.borrow_mut().saves.push(Started {
            id: save.id,
            profile: save.profile_name,
            expected: save.expected,
            keep_mine: save.keep_mine,
        });
        let id = save.id;
        call(cx, ready(outcome), move |host: &mut Self, outcome, cx| {
            host.finish(id, outcome, cx);
        })
        .detach();
    }

    fn reload_section(&mut self, profile_name: &str, _: &mut Context<Self>) {
        self.reloads.push(profile_name.to_owned());
    }

    fn section_settled(&mut self, ok: bool, _: &mut Context<Self>) {
        self.settled.push(ok);
    }
}

impl Host {
    fn finish(&mut self, id: SaveId, outcome: Outcome, cx: &mut Context<Self>) {
        match outcome {
            Outcome::Committed => self.section_committed(id, rev("committed"), |_, _| {}, cx),
            Outcome::Changed => self.section_changed_on_disk(id, rev("disk"), cx),
            Outcome::Failed => self.section_failed(
                id,
                ServiceError::new(ServiceErrorKind::Internal, "Disk is full."),
                cx,
            ),
        }
    }

    fn load(&mut self, revision: &str, cx: &mut Context<Self>) {
        let scope = AutosaveScope::saved(NAME, LaunchMethod::ProtonRun);
        self.section_loaded(scope, rev(revision), cx);
    }
}

fn rev(hash: &str) -> RevisionHash {
    RevisionHash::new(hash)
}

fn change(revision: &str) -> ExternalChange {
    ExternalChange {
        profile_name: Some(NAME.to_owned()),
        reason: ProfileChangeKind::Saved,
        revision: Some(rev(revision)),
        origin_save_id: None,
    }
}

/// The bus echo of write `id`, which left the file at `committed`.
fn own_echo(id: SaveId) -> ExternalChange {
    ExternalChange {
        origin_save_id: Some(id),
        ..change("committed")
    }
}

fn host(cx: &mut TestAppContext) -> (Entity<Host>, Rc<RefCell<Backend>>) {
    let backend = Rc::new(RefCell::new(Backend::default()));
    let shared = backend.clone();
    let host = cx.update(|cx| {
        cx.new(|cx| Host {
            autosave: SectionAutosave::new(AutosavePolicy::default(), cx),
            profile: Some(NAME.to_owned()),
            conflict: false,
            reloads: Vec::new(),
            settled: Vec::new(),
            backend: shared,
        })
    });
    (host, backend)
}

fn read<R>(host: &Entity<Host>, cx: &TestAppContext, f: impl FnOnce(&Host) -> R) -> R {
    host.read_with(cx, |host, _| f(host))
}

fn advance(cx: &mut TestAppContext, by: Duration) {
    cx.executor().advance_clock(by);
    cx.run_until_parked();
}

fn edit(host: &Entity<Host>, cx: &mut TestAppContext, revision: &str) {
    host.update(cx, |host, cx| {
        host.section_edited(AutosaveSection::Environment, rev(revision), cx);
    });
}

/// Edits the environment, then flushes: one write starts, and the fake answers it.
fn edit_and_flush(host: &Entity<Host>, cx: &mut TestAppContext, revision: &str) {
    host.update(cx, |host, cx| {
        host.section_edited(AutosaveSection::Environment, rev(revision), cx);
        host.section_flush(cx);
    });
    cx.run_until_parked();
}

fn saves(backend: &Rc<RefCell<Backend>>) -> Vec<Started> {
    backend.borrow().saves.clone()
}

#[gpui::test]
fn an_edit_arms_one_timer_and_its_tick_writes(cx: &mut TestAppContext) {
    let (host, backend) = host(cx);
    host.update(cx, |host, cx| host.load("r1", cx));
    assert!(
        !read(&host, cx, |h| h.autosave.timer_armed()),
        "idle: no timer"
    );

    edit(&host, cx, "r2");
    assert!(read(&host, cx, |h| h.autosave.timer_armed()));
    assert!(read(&host, cx, |h| h.autosave.has_unsaved()));
    assert!(
        backend.borrow().saves.is_empty(),
        "nothing before the debounce"
    );

    advance(cx, DEBOUNCE);
    let started = saves(&backend);
    assert_eq!(started.len(), 1);
    assert_eq!(
        (
            started[0].profile.as_str(),
            started[0].expected.as_ref(),
            started[0].keep_mine
        ),
        (NAME, Some(&rev("r1")), false)
    );
    // Committed with the revision the machine expected: "saved" holds for 3 s on the
    // same single timer, then everything rests.
    assert_eq!(
        read(&host, cx, |h| h.autosave.base_revision().cloned()),
        Some(rev("committed"))
    );
    assert_eq!(
        read(&host, cx, |h| h.autosave.status().tone),
        AutosaveTone::Success
    );
    assert!(read(&host, cx, |h| h.autosave.timer_armed()));
    assert_eq!(read(&host, cx, |h| h.settled.clone()), [true]);
    advance(cx, SAVED_HOLD);
    assert_eq!(
        read(&host, cx, |h| h.autosave.status().tone),
        AutosaveTone::Idle
    );
    assert!(!read(&host, cx, |h| h.autosave.timer_armed()));
    assert!(!read(&host, cx, |h| h.autosave.has_unsaved()));
    assert!(!read(&host, cx, |h| h.autosave.is_saving()));
}

#[gpui::test]
fn a_failed_write_keeps_the_edit_until_retry_writes_it_again(cx: &mut TestAppContext) {
    let (host, backend) = host(cx);
    backend.borrow_mut().behaviour = Behaviour::Fail;
    host.update(cx, |host, cx| host.load("r1", cx));
    edit_and_flush(&host, cx, "r2");
    assert_eq!(saves(&backend).len(), 1);
    assert_eq!(
        read(&host, cx, |h| h.autosave.status().tone),
        AutosaveTone::Error
    );
    assert!(read(&host, cx, |h| h.autosave.has_unsaved()));
    assert!(!read(&host, cx, |h| h.autosave.is_saving()));
    assert!(!read(&host, cx, |h| h.conflict));
    assert_eq!(read(&host, cx, |h| h.settled.clone()), [false]);

    backend.borrow_mut().behaviour = Behaviour::Commit;
    host.update(cx, SectionAutosaveHost::section_retry);
    cx.run_until_parked();
    assert_eq!(saves(&backend).len(), 2);
    assert!(!read(&host, cx, |h| h.autosave.has_unsaved()));
    assert_eq!(read(&host, cx, |h| h.settled.clone()), [false, true]);
}

#[gpui::test]
fn a_changed_file_raises_the_conflict_and_reloading_theirs_reloads(cx: &mut TestAppContext) {
    let (host, backend) = host(cx);
    backend.borrow_mut().behaviour = Behaviour::Changed;
    host.update(cx, |host, cx| host.load("r1", cx));
    edit_and_flush(&host, cx, "r2");
    assert!(read(&host, cx, |h| h.conflict), "published to the view");
    assert!(read(&host, cx, |h| h.autosave.conflict()));
    assert_eq!(
        read(&host, cx, |h| h.autosave.status().tone),
        AutosaveTone::Warning
    );
    assert_eq!(read(&host, cx, |h| h.settled.clone()), [false]);

    host.update(cx, |host, cx| host.section_resolve(false, cx));
    assert_eq!(read(&host, cx, |h| h.reloads.clone()), [NAME]);
    assert!(!read(&host, cx, |h| h.conflict));
    assert!(!read(&host, cx, |h| h.autosave.has_unsaved()));
    // The view re-reads the file and reports it: the reload is answered, the runner rests.
    host.update(cx, |host, cx| host.load("disk", cx));
    assert_eq!(
        read(&host, cx, |h| h.autosave.base_revision().cloned()),
        Some(rev("disk"))
    );
    assert!(!read(&host, cx, |h| h.autosave.timer_armed()));
    assert_eq!(
        read(&host, cx, |h| h.autosave.status().tone),
        AutosaveTone::Idle
    );
}

#[gpui::test]
fn a_failed_keep_mine_write_keeps_its_mode_for_the_retry(cx: &mut TestAppContext) {
    let (host, backend) = host(cx);
    backend.borrow_mut().behaviour = Behaviour::Changed;
    host.update(cx, |host, cx| host.load("r1", cx));
    edit_and_flush(&host, cx, "r2");
    assert!(read(&host, cx, |h| h.conflict));

    backend.borrow_mut().behaviour = Behaviour::Fail;
    host.update(cx, |host, cx| host.section_resolve(true, cx));
    cx.run_until_parked();
    assert_eq!(
        saves(&backend).last().map(|save| save.keep_mine),
        Some(true)
    );
    assert!(read(&host, cx, |h| h.autosave.has_unsaved()));

    backend.borrow_mut().behaviour = Behaviour::Commit;
    host.update(cx, SectionAutosaveHost::section_retry);
    cx.run_until_parked();
    assert_eq!(
        saves(&backend).last().map(|save| save.keep_mine),
        Some(true),
        "the retry replays the merge"
    );
    assert!(!read(&host, cx, |h| h.autosave.has_unsaved()));
    assert!(!read(&host, cx, |h| h.conflict));
}

#[gpui::test]
fn settle_then_runs_its_work_once_the_writes_land(cx: &mut TestAppContext) {
    let (host, backend) = host(cx);
    host.update(cx, |host, cx| host.load("r1", cx));
    let answers: Rc<RefCell<Vec<bool>>> = Default::default();
    let settle = |host: &Entity<Host>, cx: &mut TestAppContext| {
        let answers = answers.clone();
        host.update(cx, |host, cx| {
            let then: Rc<dyn Fn(bool, &mut gpui::App)> =
                Rc::new(move |ok, _| answers.borrow_mut().push(ok));
            host.section_settle_then(then, cx);
        });
        cx.run_until_parked();
    };

    edit(&host, cx, "r2");
    settle(&host, cx);
    assert_eq!(saves(&backend).len(), 1, "flushed at once");
    assert_eq!(
        &*answers.borrow(),
        &[true],
        "answered once the write landed"
    );
    assert_eq!(read(&host, cx, |h| h.settled.clone()), [true]);

    // Nothing pending: at once.
    settle(&host, cx);
    assert_eq!(&*answers.borrow(), &[true, true]);
    assert_eq!(saves(&backend).len(), 1);

    // A failed write answers false: the edits are not silently dropped.
    backend.borrow_mut().behaviour = Behaviour::Fail;
    edit(&host, cx, "r3");
    settle(&host, cx);
    assert_eq!(answers.borrow().last(), Some(&false));
    // The at-once answer above never reached the settle step.
    assert_eq!(read(&host, cx, |h| h.settled.clone()), [true, false]);
    assert!(read(&host, cx, |h| h.autosave.has_unsaved()));
}

#[gpui::test]
fn an_outside_change_reloads_a_clean_section_and_waits_for_a_keep_mine_write(
    cx: &mut TestAppContext,
) {
    let (host, backend) = host(cx);
    host.update(cx, |host, cx| {
        host.load("r1", cx);
        host.section_external(change("disk"), cx);
    });
    assert_eq!(read(&host, cx, |h| h.reloads.clone()), [NAME]);

    // "Keep my changes" runs: a change that arrives meanwhile is held until it lands.
    backend.borrow_mut().behaviour = Behaviour::Changed;
    host.update(cx, |host, cx| host.load("r1", cx));
    edit_and_flush(&host, cx, "r2");
    backend.borrow_mut().behaviour = Behaviour::Commit;
    host.update(cx, |host, cx| {
        host.section_resolve(true, cx);
        // Delivered after the merge's own echo: it landed after the merge.
        let id = host.backend.borrow().saves.last().expect("the merge").id;
        host.section_external(own_echo(id), cx);
        host.section_external(change("later"), cx);
    });
    assert_eq!(read(&host, cx, |h| h.reloads.len()), 1, "held");
    cx.run_until_parked();
    assert_eq!(
        read(&host, cx, |h| h.reloads.clone()),
        [NAME, NAME],
        "replayed once the merge landed"
    );
}

#[gpui::test]
fn a_write_of_a_profile_the_view_left_is_dropped(cx: &mut TestAppContext) {
    let (host, backend) = host(cx);
    host.update(cx, |host, cx| host.load("r1", cx));
    // The write starts; the fake has not answered.
    host.update(cx, |host, cx| {
        host.section_edited(AutosaveSection::Environment, rev("r2"), cx);
        host.section_flush(cx);
    });
    let id = saves(&backend)[0].id;
    assert!(read(&host, cx, |h| h.autosave.is_saving()));

    // The view shows another profile before the write lands.
    host.update(cx, |host, cx| {
        host.profile = Some("beta".to_owned());
        host.section_committed(
            id,
            rev("committed"),
            |_, _| panic!("a dropped write adopts nothing"),
            cx,
        );
    });
    assert!(!read(&host, cx, |h| h.autosave.is_saving()));
    assert_eq!(
        read(&host, cx, |h| h.autosave.base_revision().cloned()),
        Some(rev("r1"))
    );
    assert!(
        read(&host, cx, |h| h.settled.is_empty()),
        "a dropped write settles nothing"
    );
}

/// A dedicated section write (Optimizations, Gamescope, MangoHud, Command
/// Arguments) leaves the machine's base alone by design; the runner must still
/// expect the file as its own write left it, or the next write is refused as
/// an outside change (YAN-3032). Its echo, tagged with the write's origin, is
/// recognised and changes nothing.
#[gpui::test]
fn a_section_write_after_a_committed_one_expects_the_committed_file(cx: &mut TestAppContext) {
    let (host, backend) = host(cx);
    host.update(cx, |host, cx| host.load("r1", cx));
    for (revision, echo_first) in [("gs-1", true), ("gs-2", false)] {
        host.update(cx, |host, cx| {
            host.section_edited(AutosaveSection::Gamescope, rev(revision), cx);
            host.section_flush(cx);
        });
        let id = saves(&backend).last().expect("a write").id;
        let own_echo = ExternalChange {
            origin_save_id: Some(id),
            ..change("committed")
        };
        if echo_first {
            host.update(cx, |host, cx| host.section_external(own_echo.clone(), cx));
        }
        cx.run_until_parked();
        if !echo_first {
            host.update(cx, |host, cx| host.section_external(own_echo, cx));
        }
    }
    let started = saves(&backend);
    assert_eq!(started.len(), 2);
    assert_eq!(started[0].expected, Some(rev("r1")));
    assert_eq!(started[1].expected, Some(rev("committed")));
    assert_eq!(
        read(&host, cx, |h| h.autosave.base_revision().cloned()),
        Some(rev("committed"))
    );
    assert!(
        read(&host, cx, |h| h.reloads.is_empty()),
        "own echoes reload nothing"
    );
    assert!(!read(&host, cx, |h| h.conflict));
}
