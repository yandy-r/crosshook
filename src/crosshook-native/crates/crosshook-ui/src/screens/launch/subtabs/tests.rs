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
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::form::KeyValueRow;
use gpui::{
    div, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _,
    TestAppContext, Window,
};

use super::{LaunchOptionsHost, LaunchProfile, LaunchSubTabs};
use crate::bridge::{
    environment_test_load, EnvironmentLoad, EnvironmentSaveJob, EnvironmentSaveOutcome,
    LaunchOptionsPort, LocalFuture,
};

#[derive(Default)]
struct Backend {
    /// The record each profile loads.
    records: BTreeMap<String, EnvVarRecord>,
    /// Every committed write: profile and record.
    saves: Vec<(String, EnvVarRecord)>,
    /// The next write fails.
    fail: bool,
    /// The readiness report every check returns.
    report: Option<OfflineReport>,
    readiness_checks: Vec<String>,
}

#[derive(Clone, Default)]
struct Fake(Rc<RefCell<Backend>>);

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
        Box::pin(ready(EnvironmentSaveOutcome::Committed {
            revision: loaded.revision.clone(),
            loaded: Box::new(loaded),
        }))
    }
}

fn record(pairs: &[(&str, &str)]) -> EnvVarRecord {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

fn report(score: u8, blocking: &[&str]) -> OfflineReport {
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

fn profile(name: &str, method: LaunchMethod, trainer: &str) -> Option<LaunchProfile> {
    Some(LaunchProfile {
        name: name.into(),
        method,
        trainer_host_path: trainer.into(),
    })
}

fn tabs_with(fake: &Fake, cx: &mut TestAppContext) -> Entity<LaunchSubTabs> {
    let host = LaunchOptionsHost {
        port: Rc::new(fake.clone()),
        announcer: None,
        overlays: None,
    };
    cx.update(|cx| cx.new(|cx| LaunchSubTabs::new(host, cx)))
}

/// Edits the Environment draft as the table would report it and blurs row `index`.
fn edit_rows(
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

fn env_record(tabs: &Entity<LaunchSubTabs>, cx: &mut TestAppContext) -> Option<EnvVarRecord> {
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
    // Without a trainer no check runs (Classic gates it on the trainer path).
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("beta", LaunchMethod::ProtonRun, ""), cx);
    });
    cx.run_until_parked();
    assert_eq!(fake.0.borrow().readiness_checks.len(), 2);
}

/// Draws the sub-tabs as Hero Detail will: inside a focus layer.
struct Harness {
    focus: FocusLayer,
    tabs: Entity<LaunchSubTabs>,
}

impl Render for Harness {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let body = LaunchSubTabs::build(&self.tabs, &mut self.focus, window, cx);
        let root = div().size_full().child(body);
        self.focus.install(root, |h: &mut Harness| &mut h.focus, cx)
    }
}

#[gpui::test]
fn the_drawn_strip_and_bodies_follow_the_selection(cx: &mut TestAppContext) {
    let fake = Fake::default();
    fake.0
        .borrow_mut()
        .records
        .insert("alpha".into(), record(&[("DXVK_HUD", "1")]));
    fake.0.borrow_mut().report = Some(report(100, &[]));
    let tabs = tabs_with(&fake, cx);
    let host = tabs.clone();
    let (sim, _view) = crate::testing::open(cx, move |_, cx| {
        cx.new(|cx| Harness {
            focus: FocusLayer::new("launch", cx),
            tabs: host,
        })
    })
    .expect("window");
    tabs.update(cx, |t, cx| {
        t.sync_profile(
            profile("alpha", LaunchMethod::ProtonRun, "/games/trainer.exe"),
            cx,
        );
    });
    cx.run_until_parked();
    sim.render(cx);
    // Proton: six tabs, the first selected; a ready report causes no switch.
    for index in 0..6 {
        let selector: &'static str = Box::leak(format!("tab:launch.tab.{index}").into_boxed_str());
        assert!(sim.drawn(cx, selector).is_some(), "{selector}");
    }
    assert!(sim.drawn(cx, "tab:launch.tab.6").is_none());
    assert!(sim.drawn(cx, "section:Launch Optimizations").is_some());

    tabs.update(cx, |t, cx| t.select(LaunchSubTab::Environment, cx));
    sim.render(cx);
    assert!(sim
        .drawn(cx, "section:Custom Environment Variables")
        .is_some());
    assert!(sim
        .drawn(
            cx,
            "Custom variables override built-in launch optimization variables when keys conflict."
        )
        .is_some());

    tabs.update(cx, |t, cx| t.select(LaunchSubTab::Offline, cx));
    sim.render(cx);
    assert!(sim.drawn(cx, "section:Offline Readiness").is_some());
    assert!(sim.drawn(cx, "launch.options.offline.badge").is_some());
}
