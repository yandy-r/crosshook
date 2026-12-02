//! The Environment tab across a profile switch and a rename: no edit is
//! dropped, the outgoing draft is not editable under the incoming name, and
//! the chip starts idle for the next profile.

use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::profile::autosave::{
    AutosaveTone, ExternalChange, ProfileChangeKind, RevisionHash,
};
use crosshook_widgets::form::KeyValueRow;
use gpui::{Entity, TestAppContext};

use super::super::LaunchSubTabs;
use super::{edit_rows, env_record, profile, record, release, tabs_with, Fake};

fn shown(tabs: &Entity<LaunchSubTabs>, cx: &mut TestAppContext) -> Option<String> {
    tabs.read_with(cx, |t, cx| {
        t.environment().read(cx).profile().map(str::to_owned)
    })
}

fn open_alpha(fake: &Fake, cx: &mut TestAppContext) -> Entity<LaunchSubTabs> {
    let tabs = tabs_with(fake, cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("alpha", LaunchMethod::ProtonRun, ""), cx);
    });
    cx.run_until_parked();
    tabs
}

#[gpui::test]
fn an_edit_typed_while_the_outgoing_write_runs_is_written_before_the_switch(
    cx: &mut TestAppContext,
) {
    let fake = Fake::default();
    fake.0
        .borrow_mut()
        .records
        .insert("beta".into(), record(&[("BETA", "1")]));
    let tabs = open_alpha(&fake, cx);
    fake.0.borrow_mut().hold = true;
    edit_rows(&tabs, vec![KeyValueRow::new("", "")], None, cx);
    edit_rows(&tabs, vec![KeyValueRow::new("A", "1")], Some(0), cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("beta", LaunchMethod::ProtonRun, ""), cx);
    });
    cx.run_until_parked();
    // The body names the outgoing profile and is not editable meanwhile.
    let switching = tabs.read_with(cx, |t, cx| {
        t.environment()
            .read(cx)
            .switching()
            .map(|(from, to)| (from.to_owned(), to.to_owned()))
    });
    assert_eq!(switching, Some(("alpha".to_owned(), "beta".to_owned())));
    // Changed (not blurred) while Alpha's write runs.
    edit_rows(
        &tabs,
        vec![KeyValueRow::new("A", "1"), KeyValueRow::new("", "")],
        None,
        cx,
    );
    edit_rows(
        &tabs,
        vec![KeyValueRow::new("A", "1"), KeyValueRow::new("B", "2")],
        None,
        cx,
    );
    release(&fake, cx);
    assert_eq!(shown(&tabs, cx).as_deref(), Some("alpha"), "still writing");
    release(&fake, cx);
    assert_eq!(
        fake.0.borrow().saves,
        [
            ("alpha".to_owned(), record(&[("A", "1")])),
            ("alpha".to_owned(), record(&[("A", "1"), ("B", "2")])),
        ]
    );
    assert_eq!(shown(&tabs, cx).as_deref(), Some("beta"));
    assert_eq!(env_record(&tabs, cx), Some(record(&[("BETA", "1")])));
}

#[gpui::test]
fn the_next_profile_starts_with_an_idle_chip(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let tabs = open_alpha(&fake, cx);
    edit_rows(&tabs, vec![KeyValueRow::new("", "")], None, cx);
    edit_rows(&tabs, vec![KeyValueRow::new("A", "1")], Some(0), cx);
    tabs.update(cx, LaunchSubTabs::flush);
    cx.run_until_parked();
    let tone = |cx: &mut TestAppContext| {
        tabs.read_with(cx, |t, cx| t.environment().read(cx).autosave_status().tone)
    };
    assert_eq!(
        tone(cx),
        AutosaveTone::Success,
        "Alpha's save holds its chip"
    );
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("beta", LaunchMethod::ProtonRun, ""), cx);
    });
    cx.run_until_parked();
    assert_eq!(tone(cx), AutosaveTone::Idle);
}

#[gpui::test]
fn a_rename_of_the_shown_profile_reloads_it_under_the_new_name(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let tabs = open_alpha(&fake, cx);
    fake.0
        .borrow_mut()
        .records
        .insert("gamma".into(), record(&[("RENAMED", "1")]));
    tabs.update(cx, |t, cx| {
        t.on_external_change(
            ExternalChange {
                profile_name: Some("gamma".into()),
                reason: ProfileChangeKind::Renamed {
                    from: "alpha".into(),
                },
                revision: Some(RevisionHash::new("renamed".to_owned())),
                origin_save_id: None,
            },
            cx,
        );
    });
    cx.run_until_parked();
    assert_eq!(shown(&tabs, cx).as_deref(), Some("gamma"));
    assert_eq!(env_record(&tabs, cx), Some(record(&[("RENAMED", "1")])));
    let error = tabs.read_with(cx, |t, cx| {
        t.environment().read(cx).load_error().map(str::to_owned)
    });
    assert_eq!(error, None);
    // A later edit saves to the new name.
    edit_rows(&tabs, vec![KeyValueRow::new("RENAMED", "2")], Some(0), cx);
    tabs.update(cx, LaunchSubTabs::flush);
    cx.run_until_parked();
    assert_eq!(
        fake.0.borrow().saves.last().cloned(),
        Some(("gamma".to_owned(), record(&[("RENAMED", "2")])))
    );
}

#[gpui::test]
fn a_settle_waiter_hears_true_only_after_an_unblurred_edit_is_written(cx: &mut TestAppContext) {
    use std::cell::RefCell;
    use std::rc::Rc;
    let fake = Fake::default();
    let tabs = open_alpha(&fake, cx);
    fake.0.borrow_mut().hold = true;
    edit_rows(&tabs, vec![KeyValueRow::new("", "")], None, cx);
    edit_rows(&tabs, vec![KeyValueRow::new("A", "1")], Some(0), cx);
    let heard: Rc<RefCell<Vec<bool>>> = Rc::default();
    let sink = heard.clone();
    tabs.update(cx, |t, cx| {
        t.settle_then(Rc::new(move |ok, _| sink.borrow_mut().push(ok)), cx);
    });
    cx.run_until_parked();
    // Typed while the write runs, never blurred.
    edit_rows(&tabs, vec![KeyValueRow::new("A", "2")], None, cx);
    release(&fake, cx);
    assert!(
        heard.borrow().is_empty(),
        "the typed edit is not on disk yet"
    );
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(400));
    cx.run_until_parked();
    release(&fake, cx);
    assert_eq!(*heard.borrow(), [true]);
    assert_eq!(
        fake.0.borrow().saves.last().cloned(),
        Some(("alpha".to_owned(), record(&[("A", "2")])))
    );
}
