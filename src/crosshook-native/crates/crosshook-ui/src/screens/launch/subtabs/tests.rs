//! The launch options sub-tabs over a fake port: the strip, the Environment
//! autosave and the Offline auto-switch, and the drawn strip and bodies.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::future::ready;
use std::rc::Rc;

use crosshook_view_model::launch::options::{
    EnvVarRecord, LaunchSubTab, OfflineReport, VerifiedTrainerHash,
};
use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use crosshook_widgets::form::KeyValueRow;
use gpui::{AppContext as _, Entity, TestAppContext};

use super::{LaunchOptionsHost, LaunchProfile, LaunchSubTabs};

mod drawn;
mod switching;
use crate::bridge::{
    environment_test_load, EnvironmentLoad, EnvironmentSaveJob, EnvironmentSaveOutcome,
    LaunchOptionsPort, LocalFuture,
};

#[derive(Default)]
pub(super) struct Backend {
    /// The record each profile loads.
    pub records: BTreeMap<String, EnvVarRecord>,
    /// Every committed write: profile and record.
    pub saves: Vec<(String, EnvVarRecord)>,
    /// The next write fails.
    pub fail: bool,
    /// Every write without keep-mine finds the file changed on disk.
    pub changed: bool,
    /// Writes land on disk at once but answer only when released.
    pub hold: bool,
    /// The answers of held writes, oldest first.
    pub held: Vec<tokio::sync::oneshot::Sender<()>>,
    /// The readiness report every check returns.
    pub report: Option<OfflineReport>,
    pub readiness_checks: Vec<String>,
}

#[derive(Clone, Default)]
pub(super) struct Fake(pub Rc<RefCell<Backend>>);

impl LaunchOptionsPort for Fake {
    fn offline_readiness(&self, name: String) -> LocalFuture<Result<OfflineReport, ServiceError>> {
        self.0.borrow_mut().readiness_checks.push(name.clone());
        let report = self.0.borrow().report.clone();
        Box::pin(ready(
            report
                .map(|r| OfflineReport {
                    profile_name: name,
                    ..r
                })
                .ok_or_else(|| {
                    ServiceError::new(ServiceErrorKind::Unavailable, "metadata store unavailable")
                }),
        ))
    }

    fn verify_trainer_hash(
        &self,
        _name: String,
    ) -> LocalFuture<Result<VerifiedTrainerHash, ServiceError>> {
        Box::pin(ready(Ok(VerifiedTrainerHash {
            hash: "00".into(),
            from_cache: false,
            file_size: 1,
        })))
    }

    fn load_environment(&self, name: String) -> LocalFuture<Result<EnvironmentLoad, ServiceError>> {
        let record = self
            .0
            .borrow()
            .records
            .get(&name)
            .cloned()
            .unwrap_or_default();
        Box::pin(ready(Ok(environment_test_load(&record))))
    }

    fn save_environment(&self, job: EnvironmentSaveJob) -> LocalFuture<EnvironmentSaveOutcome> {
        if self.0.borrow().changed && !job.keep_mine {
            return Box::pin(ready(EnvironmentSaveOutcome::ChangedOnDisk {
                revision: crosshook_view_model::profile::autosave::RevisionHash::new(
                    "disk".to_owned(),
                ),
            }));
        }
        if std::mem::take(&mut self.0.borrow_mut().fail) {
            return Box::pin(ready(EnvironmentSaveOutcome::Failed(ServiceError::new(
                ServiceErrorKind::Internal,
                "Disk is full.",
            ))));
        }
        let mut backend = self.0.borrow_mut();
        backend.saves.push((job.name.clone(), job.env_vars.clone()));
        backend.records.insert(job.name, job.env_vars.clone());
        let loaded = environment_test_load(&job.env_vars);
        if backend.hold {
            let (release, released) = tokio::sync::oneshot::channel();
            backend.held.push(release);
            return Box::pin(async move {
                let _ = released.await;
                EnvironmentSaveOutcome::Committed {
                    revision: loaded.revision.clone(),
                    loaded: Box::new(loaded),
                }
            });
        }
        Box::pin(ready(EnvironmentSaveOutcome::Committed {
            revision: loaded.revision.clone(),
            loaded: Box::new(loaded),
        }))
    }
}

pub(super) fn record(pairs: &[(&str, &str)]) -> EnvVarRecord {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

pub(super) fn report(score: u8, blocking: &[&str]) -> OfflineReport {
    OfflineReport {
        profile_name: String::new(),
        score,
        readiness_state: "ready".into(),
        trainer_type: "unknown".into(),
        checks: Vec::new(),
        blocking_reasons: blocking.iter().map(|r| (*r).to_owned()).collect(),
        checked_at: "2026-12-02T12:00:00Z".into(),
    }
}

pub(super) fn profile(name: &str, method: LaunchMethod, trainer: &str) -> Option<LaunchProfile> {
    Some(LaunchProfile {
        name: name.into(),
        method,
        trainer_host_path: trainer.into(),
    })
}

pub(super) fn tabs_with(fake: &Fake, cx: &mut TestAppContext) -> Entity<LaunchSubTabs> {
    let host = LaunchOptionsHost {
        port: Rc::new(fake.clone()),
        announcer: None,
        overlays: None,
    };
    cx.update(|cx| cx.new(|cx| LaunchSubTabs::new(host, cx)))
}

/// Edits the Environment draft as the table would report it and blurs row `index`.
pub(super) fn edit_rows(
    tabs: &Entity<LaunchSubTabs>,
    rows: Vec<KeyValueRow>,
    blur: Option<usize>,
    cx: &mut TestAppContext,
) {
    tabs.update(cx, |tabs, cx| {
        tabs.environment().update(cx, |env, cx| {
            env.rows_changed(rows.clone(), cx);
            if let Some(index) = blur {
                env.cell_blurred(
                    crosshook_widgets::form::KeyValueBlur {
                        index,
                        cell: crosshook_widgets::form::KeyValueCell::Key,
                        rows,
                    },
                    cx,
                );
            }
        });
    });
}

pub(super) fn env_record(
    tabs: &Entity<LaunchSubTabs>,
    cx: &mut TestAppContext,
) -> Option<EnvVarRecord> {
    tabs.read_with(cx, |tabs, cx| tabs.environment().read(cx).record().cloned())
}

#[gpui::test]
fn the_strip_shows_the_methods_tabs_and_resets_on_a_profile_change(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let tabs = tabs_with(&fake, cx);
    assert!(tabs.read_with(cx, |t, _| t.tabs()).is_empty());
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("alpha", LaunchMethod::Native, ""), cx);
    });
    cx.run_until_parked();
    assert_eq!(
        tabs.read_with(cx, |t, _| t.tabs()),
        [LaunchSubTab::Environment, LaunchSubTab::Offline]
    );
    assert_eq!(
        tabs.read_with(cx, |t, _| t.selected()),
        Some(LaunchSubTab::Environment)
    );
    // The same profile on Steam: the strip grows, the selection stays visible.
    tabs.update(cx, |t, cx| {
        t.select(LaunchSubTab::Offline, cx);
        t.sync_profile(profile("alpha", LaunchMethod::SteamApplaunch, ""), cx);
    });
    assert_eq!(tabs.read_with(cx, |t, _| t.tabs()).len(), 7);
    assert_eq!(
        tabs.read_with(cx, |t, _| t.selected()),
        Some(LaunchSubTab::Offline)
    );
    // Another profile: back to its first visible tab.
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("beta", LaunchMethod::ProtonRun, ""), cx);
    });
    let first = tabs.read_with(cx, |t, _| t.tabs()[0]);
    assert_eq!(tabs.read_with(cx, |t, _| t.selected()), Some(first));
    // No profile: no strip.
    tabs.update(cx, |t, cx| t.sync_profile(None, cx));
    assert_eq!(tabs.read_with(cx, |t, _| t.selected()), None);
}

#[gpui::test]
fn a_valid_environment_edit_saves_on_flush_and_an_invalid_one_never_does(cx: &mut TestAppContext) {
    let fake = Fake::default();
    fake.0
        .borrow_mut()
        .records
        .insert("alpha".into(), record(&[("DXVK_HUD", "1")]));
    let tabs = tabs_with(&fake, cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("alpha", LaunchMethod::ProtonRun, ""), cx);
    });
    cx.run_until_parked();
    assert_eq!(env_record(&tabs, cx), Some(record(&[("DXVK_HUD", "1")])));

    // A duplicate key is invalid: nothing is reported or written.
    edit_rows(
        &tabs,
        vec![
            KeyValueRow::new("DXVK_HUD", "1"),
            KeyValueRow::new("DXVK_HUD", "2"),
        ],
        Some(1),
        cx,
    );
    tabs.update(cx, super::LaunchSubTabs::flush);
    cx.run_until_parked();
    assert!(fake.0.borrow().saves.is_empty());
    assert!(!tabs.read_with(cx, super::LaunchSubTabs::has_unsaved));

    // Fixing the key and leaving the field saves the record.
    edit_rows(
        &tabs,
        vec![
            KeyValueRow::new("DXVK_HUD", "1"),
            KeyValueRow::new("PROTON_LOG", "1"),
        ],
        Some(1),
        cx,
    );
    assert!(tabs.read_with(cx, super::LaunchSubTabs::has_unsaved));
    tabs.update(cx, super::LaunchSubTabs::flush);
    cx.run_until_parked();
    let want = record(&[("DXVK_HUD", "1"), ("PROTON_LOG", "1")]);
    assert_eq!(fake.0.borrow().saves, [("alpha".to_owned(), want.clone())]);
    assert_eq!(env_record(&tabs, cx), Some(want));

    // Removing a row saves without it at once (no blur needed).
    edit_rows(&tabs, vec![KeyValueRow::new("PROTON_LOG", "1")], None, cx);
    tabs.update(cx, super::LaunchSubTabs::flush);
    cx.run_until_parked();
    assert_eq!(
        fake.0.borrow().saves.last().map(|(_, r)| r.clone()),
        Some(record(&[("PROTON_LOG", "1")]))
    );
}

#[gpui::test]
fn a_failed_environment_write_keeps_the_edit_until_retry(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let tabs = tabs_with(&fake, cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("alpha", LaunchMethod::ProtonRun, ""), cx);
    });
    cx.run_until_parked();
    fake.0.borrow_mut().fail = true;
    edit_rows(&tabs, vec![KeyValueRow::new("", "")], None, cx);
    edit_rows(
        &tabs,
        vec![KeyValueRow::new("WINEDEBUG", "-all")],
        Some(0),
        cx,
    );
    tabs.update(cx, super::LaunchSubTabs::flush);
    cx.run_until_parked();
    assert!(fake.0.borrow().saves.is_empty());
    assert!(tabs.read_with(cx, super::LaunchSubTabs::has_unsaved));
    tabs.update(cx, super::LaunchSubTabs::retry);
    cx.run_until_parked();
    assert_eq!(
        fake.0.borrow().saves,
        [("alpha".to_owned(), record(&[("WINEDEBUG", "-all")]))]
    );
    assert!(!tabs.read_with(cx, super::LaunchSubTabs::has_unsaved));
}

#[gpui::test]
fn a_profile_switch_waits_for_the_outgoing_write(cx: &mut TestAppContext) {
    let fake = Fake::default();
    fake.0
        .borrow_mut()
        .records
        .insert("beta".into(), record(&[("BETA", "1")]));
    let tabs = tabs_with(&fake, cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("alpha", LaunchMethod::ProtonRun, ""), cx);
    });
    cx.run_until_parked();
    edit_rows(&tabs, vec![KeyValueRow::new("", "")], None, cx);
    edit_rows(&tabs, vec![KeyValueRow::new("ALPHA", "1")], Some(0), cx);
    // Switching away flushes Alpha's edit first, then shows Beta.
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("beta", LaunchMethod::ProtonRun, ""), cx);
    });
    cx.run_until_parked();
    assert_eq!(
        fake.0.borrow().saves,
        [("alpha".to_owned(), record(&[("ALPHA", "1")]))]
    );
    assert_eq!(
        tabs.read_with(cx, |t, cx| t
            .environment()
            .read(cx)
            .profile()
            .map(str::to_owned)),
        Some("beta".to_owned())
    );
    assert_eq!(env_record(&tabs, cx), Some(record(&[("BETA", "1")])));
}

#[gpui::test]
fn an_offline_concern_switches_to_the_offline_tab_once(cx: &mut TestAppContext) {
    let fake = Fake::default();
    fake.0.borrow_mut().report = Some(report(40, &["Trainer needs network"]));
    let tabs = tabs_with(&fake, cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(
            profile("alpha", LaunchMethod::ProtonRun, "/games/trainer.exe"),
            cx,
        );
    });
    cx.run_until_parked();
    assert_eq!(fake.0.borrow().readiness_checks, ["alpha"]);
    assert_eq!(
        tabs.read_with(cx, |t, _| t.selected()),
        Some(LaunchSubTab::Offline)
    );
    // A manual choice stands while the concern lasts (a resync re-checks).
    tabs.update(cx, |t, cx| {
        t.select(LaunchSubTab::Environment, cx);
        t.on_ui_event(&crate::bridge::UiEvent::Resync, cx);
    });
    cx.run_until_parked();
    assert_eq!(fake.0.borrow().readiness_checks.len(), 2);
    assert_eq!(
        tabs.read_with(cx, |t, _| t.selected()),
        Some(LaunchSubTab::Environment)
    );
    // Hiding the profile and showing it again re-runs the check.
    tabs.update(cx, |t, cx| t.sync_profile(None, cx));
    tabs.update(cx, |t, cx| {
        t.sync_profile(
            profile("alpha", LaunchMethod::ProtonRun, "/games/trainer.exe"),
            cx,
        );
    });
    cx.run_until_parked();
    assert_eq!(fake.0.borrow().readiness_checks.len(), 3);
    // Without a trainer no check runs (Classic gates it on the trainer path).
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("beta", LaunchMethod::ProtonRun, ""), cx);
    });
    cx.run_until_parked();
    assert_eq!(fake.0.borrow().readiness_checks.len(), 3);
}

#[gpui::test]
fn clearing_mid_write_then_showing_the_profile_again_starts_clean(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let tabs = tabs_with(&fake, cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("alpha", LaunchMethod::ProtonRun, ""), cx);
    });
    cx.run_until_parked();
    edit_rows(&tabs, vec![KeyValueRow::new("", "")], None, cx);
    // Typed, never blurred: clearing still writes it, then forgets the profile.
    edit_rows(&tabs, vec![KeyValueRow::new("DXVK_HUD", "1")], None, cx);
    tabs.update(cx, |t, cx| t.sync_profile(None, cx));
    cx.run_until_parked();
    assert_eq!(
        fake.0.borrow().saves,
        [("alpha".to_owned(), record(&[("DXVK_HUD", "1")]))]
    );
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("alpha", LaunchMethod::ProtonRun, ""), cx);
    });
    cx.run_until_parked();
    let (conflict, unsaved) = tabs.read_with(cx, |t, cx| {
        (t.environment().read(cx).conflict(), t.has_unsaved(cx))
    });
    assert!(!conflict && !unsaved);
    assert_eq!(env_record(&tabs, cx), Some(record(&[("DXVK_HUD", "1")])));
}

#[gpui::test]
fn a_typed_edit_without_a_blur_is_written_by_flush(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let tabs = tabs_with(&fake, cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("alpha", LaunchMethod::ProtonRun, ""), cx);
    });
    cx.run_until_parked();
    edit_rows(&tabs, vec![KeyValueRow::new("", "")], None, cx);
    edit_rows(&tabs, vec![KeyValueRow::new("WINEDEBUG", "-all")], None, cx);
    tabs.update(cx, LaunchSubTabs::flush);
    cx.run_until_parked();
    assert_eq!(
        fake.0.borrow().saves,
        [("alpha".to_owned(), record(&[("WINEDEBUG", "-all")]))]
    );
}

#[gpui::test]
fn a_file_changed_on_disk_raises_a_conflict_that_keep_mine_resolves(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let tabs = tabs_with(&fake, cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("alpha", LaunchMethod::ProtonRun, ""), cx);
    });
    cx.run_until_parked();
    fake.0.borrow_mut().changed = true;
    edit_rows(&tabs, vec![KeyValueRow::new("", "")], None, cx);
    edit_rows(&tabs, vec![KeyValueRow::new("MINE", "1")], Some(0), cx);
    tabs.update(cx, LaunchSubTabs::flush);
    cx.run_until_parked();
    assert!(fake.0.borrow().saves.is_empty());
    assert!(tabs.read_with(cx, |t, cx| t.environment().read(cx).conflict()));
    tabs.update(cx, |t, cx| {
        t.environment()
            .update(cx, |env, cx| env.resolve_conflict(true, cx));
    });
    cx.run_until_parked();
    assert_eq!(
        fake.0.borrow().saves,
        [("alpha".to_owned(), record(&[("MINE", "1")]))]
    );
    assert!(!tabs.read_with(cx, |t, cx| t.environment().read(cx).conflict()));
}

#[gpui::test]
fn syncing_the_same_profile_again_does_not_redraw(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let tabs = tabs_with(&fake, cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("alpha", LaunchMethod::ProtonRun, ""), cx);
    });
    cx.run_until_parked();
    let notified = Rc::new(std::cell::Cell::new(0));
    let count = notified.clone();
    let _subscription = cx.update(|cx| cx.observe(&tabs, move |_, _| count.set(count.get() + 1)));
    for _ in 0..3 {
        tabs.update(cx, |t, cx| {
            t.sync_profile(profile("alpha", LaunchMethod::ProtonRun, ""), cx);
        });
    }
    cx.run_until_parked();
    assert_eq!(notified.get(), 0);
}

/// Answers the oldest held write.
pub(super) fn release(fake: &Fake, cx: &mut TestAppContext) {
    let release = fake.0.borrow_mut().held.remove(0);
    release.send(()).expect("write waiting");
    cx.run_until_parked();
}

#[gpui::test]
fn a_clear_waits_for_the_running_write_and_the_one_queued_behind_it(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let tabs = tabs_with(&fake, cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("alpha", LaunchMethod::ProtonRun, ""), cx);
    });
    cx.run_until_parked();
    fake.0.borrow_mut().hold = true;
    edit_rows(&tabs, vec![KeyValueRow::new("", "")], None, cx);
    edit_rows(&tabs, vec![KeyValueRow::new("A", "1")], Some(0), cx);
    tabs.update(cx, LaunchSubTabs::flush);
    cx.run_until_parked();
    // A second edit queues behind the running write; then the host clears.
    edit_rows(&tabs, vec![KeyValueRow::new("A", "2")], Some(0), cx);
    tabs.update(cx, |t, cx| t.sync_profile(None, cx));
    cx.run_until_parked();
    release(&fake, cx);
    release(&fake, cx);
    assert_eq!(
        fake.0.borrow().saves,
        [
            ("alpha".to_owned(), record(&[("A", "1")])),
            ("alpha".to_owned(), record(&[("A", "2")])),
        ]
    );
    assert_eq!(
        tabs.read_with(cx, |t, cx| t
            .environment()
            .read(cx)
            .profile()
            .map(str::to_owned)),
        None
    );
}

#[gpui::test]
fn an_automatic_reload_keeps_edits_the_autosave_has_not_seen(cx: &mut TestAppContext) {
    use crosshook_view_model::profile::autosave::{
        ExternalChange, ProfileChangeKind, RevisionHash,
    };
    let fake = Fake::default();
    let tabs = tabs_with(&fake, cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("alpha", LaunchMethod::ProtonRun, ""), cx);
    });
    cx.run_until_parked();
    // Typed, never blurred; meanwhile another writer changes the file.
    edit_rows(&tabs, vec![KeyValueRow::new("", "")], None, cx);
    edit_rows(&tabs, vec![KeyValueRow::new("MINE", "1")], None, cx);
    fake.0
        .borrow_mut()
        .records
        .insert("alpha".into(), record(&[("THEIRS", "1")]));
    tabs.update(cx, |t, cx| {
        t.on_external_change(
            ExternalChange {
                profile_name: Some("alpha".into()),
                reason: ProfileChangeKind::Saved,
                revision: Some(RevisionHash::new("outside".to_owned())),
                origin_save_id: None,
            },
            cx,
        );
    });
    cx.run_until_parked();
    let rows = tabs.read_with(cx, |t, cx| {
        t.environment()
            .read(cx)
            .draft()
            .map(crosshook_view_model::launch::options::EnvironmentDraft::to_env_vars)
    });
    assert_eq!(rows, Some(record(&[("MINE", "1")])));
    tabs.update(cx, LaunchSubTabs::flush);
    cx.run_until_parked();
    assert_eq!(
        fake.0.borrow().saves.last().cloned(),
        Some(("alpha".to_owned(), record(&[("MINE", "1")])))
    );
}
