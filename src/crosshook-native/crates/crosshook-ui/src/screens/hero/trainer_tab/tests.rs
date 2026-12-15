use std::cell::RefCell;
use std::future::ready;

use crosshook_view_model::hero::{InjectionLevel, InjectionRow, InjectionSource};
use crosshook_view_model::library::SessionKind;
use gpui::TestAppContext;

use super::*;
use crate::bridge::{
    trainer_test_load, InjectionSeverity, LocalFuture, TrainerSaveJob, TrainerSaveOutcome,
};

#[derive(Default)]
struct Backend {
    saves: Vec<(String, TrainerDraft)>,
    attempts: usize,
    fail: bool,
    changed: bool,
    load_draft: TrainerDraft,
}

#[derive(Clone, Default)]
pub(crate) struct Fake(Rc<RefCell<Backend>>);

#[cfg(feature = "test-support")]
impl Fake {
    pub(crate) fn set_fail(&self, fail: bool) {
        self.0.borrow_mut().fail = fail;
    }

    pub(crate) fn attempts(&self) -> usize {
        self.0.borrow().attempts
    }

    pub(crate) fn last_saved_path(&self) -> Option<String> {
        self.0
            .borrow()
            .saves
            .last()
            .map(|(_, draft)| draft.trainer_path.clone())
    }
}

#[cfg(feature = "test-support")]
pub(crate) fn edit_path(tab: &gpui::Entity<TrainerTab>, path: &str, cx: &mut TestAppContext) {
    tab.update(cx, |tab, cx| {
        tab.draft.as_mut().expect("loaded Trainer tab").trainer_path = path.into();
        tab.edited(cx);
    });
}

impl Fake {
    /// The draft of the last committed write, if any.
    pub(super) fn last_saved(&self) -> Option<TrainerDraft> {
        self.0.borrow().saves.last().map(|(_, draft)| draft.clone())
    }
}

impl TrainerPort for Fake {
    fn load(&self, _name: String) -> LocalFuture<Result<TrainerLoad, ServiceError>> {
        let draft = self.0.borrow().load_draft.clone();
        Box::pin(ready(Ok(trainer_test_load(draft))))
    }

    fn save(&self, job: TrainerSaveJob) -> LocalFuture<TrainerSaveOutcome> {
        self.0.borrow_mut().attempts += 1;
        if self.0.borrow().changed && !job.keep_mine {
            return Box::pin(ready(TrainerSaveOutcome::ChangedOnDisk {
                revision: crosshook_view_model::profile::autosave::RevisionHash::new(
                    "disk".to_owned(),
                ),
            }));
        }
        if self.0.borrow().fail {
            return Box::pin(ready(TrainerSaveOutcome::Failed(ServiceError::new(
                crosshook_view_model::ServiceErrorKind::Internal,
                "Disk is full.",
            ))));
        }
        self.0
            .borrow_mut()
            .saves
            .push((job.name.clone(), job.draft.clone()));
        let loaded = trainer_test_load(job.draft);
        let revision = crate::bridge::trainer_loaded_revision(&loaded.base);
        Box::pin(ready(TrainerSaveOutcome::Committed {
            loaded: Box::new(loaded),
            revision,
        }))
    }

    fn trainer_types(&self) -> LocalFuture<Result<Vec<TrainerTypeOption>, ServiceError>> {
        Box::pin(ready(Ok(vec![TrainerTypeOption {
            id: "unknown".into(),
            display_name: "Unknown".into(),
            requires_network: false,
        }])))
    }
}

fn injection(profile: &str, message: &str) -> SessionUpdate {
    SessionUpdate::Injection {
        severity: InjectionSeverity::Info,
        message: message.into(),
        profile_name: profile.into(),
        timestamp: "2026-06-05T12:00:00.000Z".into(),
        source: InjectionSource::Trainer,
        session_kind: SessionKind::Trainer,
        hook_name: None,
        unsupported_runtime: false,
    }
}

pub(super) fn tab_with(fake: Fake, cx: &mut TestAppContext) -> Entity<TrainerTab> {
    cx.update(|cx| cx.new(|cx| TrainerTab::new(Some(Rc::new(fake)), None, None, None, cx)))
}

#[gpui::test]
fn injection_rows_scope_to_the_trainer_session_and_cap_at_200(cx: &mut TestAppContext) {
    let tab = tab_with(Fake::default(), cx);
    tab.update(cx, |tab, cx| {
        tab.sync_profile("Synthetic Quest", LaunchMethod::ProtonRun, cx);
    });
    cx.run_until_parked();
    // Two trainer sessions and one game-kind row for the same profile.
    tab.update(cx, |tab, cx| {
        tab.on_session_update("trainer-1", &injection("Synthetic Quest", "own row"), cx);
        tab.on_session_update(
            "trainer-2",
            &injection("Synthetic Quest", "other session"),
            cx,
        );
        let mut game = injection("Synthetic Quest", "game row");
        if let SessionUpdate::Injection { session_kind, .. } = &mut game {
            *session_kind = SessionKind::Game;
        }
        tab.on_session_update("game-1", &game, cx);
        tab.on_session_update("trainer-1", &injection("Other Quest", "wrong profile"), cx);
    });
    assert_eq!(tab.read_with(cx, |tab, _| tab.tail_len()), 1);
    tab.update(cx, |tab, _| tab.log.flush());
    assert!(tab
        .read_with(cx, |tab, _| tab.log().shown_text())
        .contains("own row"));
    // The noted session ends; its rows stay and the next session joins.
    tab.update(cx, |tab, cx| {
        tab.on_session_update(
            "trainer-1",
            &SessionUpdate::Exited {
                code: Some(0),
                signal: None,
            },
            cx,
        );
        for index in 0..205 {
            tab.on_session_update(
                "trainer-2",
                &injection("Synthetic Quest", &format!("row {index}")),
                cx,
            );
        }
    });
    assert_eq!(tab.read_with(cx, |tab, _| tab.tail_len()), MAX_TAIL_ROWS);
    tab.update(cx, |tab, _| tab.log.flush());
    let text = tab.read_with(cx, |tab, _| tab.log().shown_text());
    assert!(text.contains("row 204"));
    assert!(!text.contains("row 0\n") && !text.contains("other session"));
    let _ = InjectionLevel::Info;
    let _ = InjectionRow {
        id: 0,
        timestamp: String::new(),
        profile_name: String::new(),
        session_id: String::new(),
        session_kind: SessionKind::Trainer,
        level: InjectionLevel::Info,
        source: InjectionSource::Trainer,
        message: String::new(),
        hook_name: None,
        unsupported_runtime: false,
    };
}

#[gpui::test]
fn trainer_edits_autosave_on_flush_and_failures_keep_the_draft(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let tab = tab_with(fake.clone(), cx);
    tab.update(cx, |tab, cx| {
        tab.sync_profile("Synthetic Quest", LaunchMethod::ProtonRun, cx);
    });
    cx.run_until_parked();
    tab.update(cx, |tab, cx| {
        tab.draft.as_mut().unwrap().injection.timeout_ms = 2500;
        tab.edited(cx);
        assert!(tab.has_unsaved(), "the edit waits for the debounce/flush");
        tab.flush(cx);
    });
    cx.run_until_parked();
    assert_eq!(fake.0.borrow().saves.len(), 1);
    assert_eq!(fake.0.borrow().saves[0].1.injection.timeout_ms, 2500);
    assert!(!tab.read_with(cx, |tab, _| tab.has_unsaved()));

    fake.0.borrow_mut().fail = true;
    tab.update(cx, |tab, cx| {
        tab.draft.as_mut().unwrap().injection.timeout_ms = 1200;
        tab.edited(cx);
        tab.flush(cx);
    });
    cx.run_until_parked();
    // The failed write keeps the edited draft and reports the error.
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.draft().unwrap().injection.timeout_ms),
        1200
    );
    assert!(tab.read_with(cx, |tab, _| tab.has_unsaved()));
    // Retry (the error state's control) writes the retained draft
    // without another edit once the failure clears.
    fake.0.borrow_mut().fail = false;
    tab.update(cx, super::TrainerTab::retry);
    cx.run_until_parked();
    assert_eq!(fake.0.borrow().saves.len(), 2);
    assert_eq!(fake.0.borrow().saves[1].1.injection.timeout_ms, 1200);
    assert!(!tab.read_with(cx, |tab, _| tab.has_unsaved()));
}

#[gpui::test]
fn a_save_finishing_after_a_profile_switch_never_adopts_the_old_base(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let tab = tab_with(fake.clone(), cx);
    tab.update(cx, |tab, cx| {
        tab.sync_profile("Alpha", LaunchMethod::ProtonRun, cx);
    });
    cx.run_until_parked();
    // Start Alpha's write, then switch to Beta before it lands.
    tab.update(cx, |tab, cx| {
        tab.draft.as_mut().unwrap().injection.timeout_ms = 2500;
        tab.edited(cx);
        tab.flush(cx);
        tab.sync_profile("Beta", LaunchMethod::ProtonRun, cx);
    });
    cx.run_until_parked();
    // Beta shows its own draft, and its next save is under Beta's name.
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.draft().unwrap().injection.timeout_ms),
        0
    );
    tab.update(cx, |tab, cx| {
        tab.draft.as_mut().unwrap().injection.timeout_ms = 7;
        tab.edited(cx);
        tab.flush(cx);
    });
    cx.run_until_parked();
    let saves = &fake.0.borrow().saves;
    assert_eq!(saves.last().unwrap().0, "Beta");
    assert_eq!(saves.last().unwrap().1.injection.timeout_ms, 7);
}

#[gpui::test]
fn refresh_refetches_a_clean_draft_and_preserves_a_dirty_one(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let tab = tab_with(fake.clone(), cx);
    tab.update(cx, |tab, cx| {
        tab.sync_profile("Synthetic Quest", LaunchMethod::ProtonRun, cx);
    });
    cx.run_until_parked();
    fake.0.borrow_mut().load_draft.injection.timeout_ms = 999;
    tab.update(cx, |tab, cx| {
        tab.refresh_if_clean(LaunchMethod::ProtonRun, cx);
    });
    cx.run_until_parked();
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.draft().unwrap().injection.timeout_ms),
        999
    );
    // A dirty draft is not overwritten by a refresh.
    tab.update(cx, |tab, cx| {
        tab.draft.as_mut().unwrap().injection.timeout_ms = 42;
        tab.edited(cx);
    });
    fake.0.borrow_mut().load_draft.injection.timeout_ms = 555;
    tab.update(cx, |tab, cx| {
        tab.refresh_if_clean(LaunchMethod::ProtonRun, cx);
    });
    cx.run_until_parked();
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.draft().unwrap().injection.timeout_ms),
        42
    );
}

#[gpui::test]
fn edits_made_while_a_save_runs_are_written_before_switching(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let tab = tab_with(fake.clone(), cx);
    tab.update(cx, |tab, cx| {
        tab.sync_profile("Alpha", LaunchMethod::ProtonRun, cx);
    });
    cx.run_until_parked();
    tab.update(cx, |tab, cx| {
        tab.draft.as_mut().unwrap().injection.timeout_ms = 100;
        tab.edited(cx);
        tab.flush(cx);
        // A second edit lands while the first write is in flight.
        tab.draft.as_mut().unwrap().injection.timeout_ms = 200;
        tab.edited(cx);
        tab.sync_profile("Beta", LaunchMethod::ProtonRun, cx);
        assert_eq!(tab.profile(), Some("Alpha"), "switch waits for the writes");
    });
    cx.run_until_parked();
    let saves = &fake.0.borrow().saves;
    assert!(
        saves
            .iter()
            .any(|(name, draft)| name == "Alpha" && draft.injection.timeout_ms == 200),
        "the queued edit was written for Alpha: {saves:?}"
    );
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.profile().map(str::to_owned)),
        Some("Beta".to_owned())
    );
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.draft().unwrap().injection.timeout_ms),
        0
    );
}

#[gpui::test]
fn an_edit_made_while_a_refresh_loads_survives_its_adoption(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let tab = tab_with(fake.clone(), cx);
    tab.update(cx, |tab, cx| {
        tab.sync_profile("Synthetic Quest", LaunchMethod::ProtonRun, cx);
    });
    cx.run_until_parked();
    fake.0.borrow_mut().load_draft.injection.timeout_ms = 999;
    fake.0.borrow_mut().load_draft.trainer_path = "/external.exe".into();
    tab.update(cx, |tab, cx| {
        tab.refresh_if_clean(LaunchMethod::ProtonRun, cx);
        // Edit only the timeout before the refresh lands.
        tab.draft.as_mut().unwrap().injection.timeout_ms = 42;
        tab.edited(cx);
    });
    cx.run_until_parked();
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.draft().unwrap().injection.timeout_ms),
        42,
        "the in-flight edit is kept, not replaced by the disk snapshot"
    );
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.draft().unwrap().trainer_path.clone()),
        "/external.exe",
        "unedited fields take the outside values, keeping the merge baseline honest"
    );
    assert!(tab.read_with(cx, |tab, _| tab.has_unsaved()));
}

#[gpui::test]
fn a_failed_switch_is_not_retried_by_renders(cx: &mut TestAppContext) {
    let fake = Fake::default();
    fake.0.borrow_mut().fail = true;
    let tab = tab_with(fake.clone(), cx);
    tab.update(cx, |tab, cx| {
        tab.sync_profile("Alpha", LaunchMethod::ProtonRun, cx);
    });
    cx.run_until_parked();
    tab.update(cx, |tab, cx| {
        tab.draft.as_mut().unwrap().injection.timeout_ms = 100;
        tab.edited(cx);
        tab.sync_profile("Beta", LaunchMethod::ProtonRun, cx);
    });
    cx.run_until_parked();
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.profile().map(str::to_owned)),
        Some("Alpha".to_owned())
    );
    let attempts = fake.0.borrow().attempts;
    assert!(attempts >= 1, "the switch flushed once");
    // Further renders (sync calls) must not retry the failed write.
    tab.update(cx, |tab, cx| {
        tab.sync_profile("Beta", LaunchMethod::ProtonRun, cx);
        tab.sync_profile("Beta", LaunchMethod::ProtonRun, cx);
    });
    cx.run_until_parked();
    assert_eq!(fake.0.borrow().attempts, attempts, "no render-driven retry");
    // Retry after the failure clears completes the retained switch.
    fake.0.borrow_mut().fail = false;
    tab.update(cx, super::TrainerTab::retry);
    cx.run_until_parked();
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.profile().map(str::to_owned)),
        Some("Beta".to_owned())
    );
}

#[gpui::test]
fn reloading_a_conflict_completes_a_retained_switch(cx: &mut TestAppContext) {
    let fake = Fake::default();
    fake.0.borrow_mut().changed = true;
    let tab = tab_with(fake.clone(), cx);
    tab.update(cx, |tab, cx| {
        tab.sync_profile("Alpha", LaunchMethod::ProtonRun, cx);
    });
    cx.run_until_parked();
    tab.update(cx, |tab, cx| {
        tab.draft.as_mut().unwrap().injection.timeout_ms = 100;
        tab.edited(cx);
        tab.sync_profile("Beta", LaunchMethod::ProtonRun, cx);
    });
    cx.run_until_parked();
    // The flushed write hit a changed file: conflict, still on Alpha.
    assert!(tab.read_with(cx, |tab, _| tab.conflict));
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.profile().map(str::to_owned)),
        Some("Alpha".to_owned())
    );
    tab.update(cx, |tab, cx| tab.resolve_conflict(false, cx));
    cx.run_until_parked();
    cx.run_until_parked();
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.profile().map(str::to_owned)),
        Some("Beta".to_owned()),
        "discarding Alpha's edits completes the switch to Beta"
    );
}

#[gpui::test]
fn a_foreign_profile_row_does_not_claim_the_tail_session(cx: &mut TestAppContext) {
    let tab = tab_with(Fake::default(), cx);
    tab.update(cx, |tab, cx| {
        tab.sync_profile("Beta", LaunchMethod::ProtonRun, cx);
    });
    cx.run_until_parked();
    tab.update(cx, |tab, cx| {
        // Still-running trainer A emits for its own profile first.
        tab.on_session_update("trainer-a", &injection("Alpha", "foreign row"), cx);
        tab.on_session_update("trainer-b", &injection("Beta", "own row"), cx);
    });
    assert_eq!(tab.read_with(cx, |tab, _| tab.tail_len()), 1);
    tab.update(cx, |tab, _| tab.log.flush());
    assert!(tab
        .read_with(cx, |tab, _| tab.log().shown_text())
        .contains("own row"));
}

#[gpui::test]
fn rows_received_before_the_tab_is_first_shown_survive_its_first_profile(cx: &mut TestAppContext) {
    // The tab is fed from launch start, but only learns its profile when it
    // first renders (the user opens the Trainer tab after the run).
    let tab = tab_with(Fake::default(), cx);
    tab.update(cx, |tab, cx| {
        tab.on_session_update("trainer-a", &injection("Alpha", "foreign row"), cx);
        tab.on_session_update(
            "trainer-b",
            &injection("Beta", "Trainer session teardown was recorded."),
            cx,
        );
    });
    tab.update(cx, |tab, cx| {
        tab.sync_profile("Beta", LaunchMethod::ProtonRun, cx);
    });
    cx.run_until_parked();
    assert_eq!(tab.read_with(cx, |tab, _| tab.tail_len()), 1);
    tab.update(cx, |tab, _| tab.log.flush());
    let text = tab.read_with(cx, |tab, _| tab.log().shown_text());
    assert!(text.contains("Trainer session teardown was recorded."));
    assert!(!text.contains("foreign row"));
    // A later switch to another profile still drops the outgoing rows.
    tab.update(cx, |tab, cx| {
        tab.sync_profile("Gamma", LaunchMethod::ProtonRun, cx);
    });
    cx.run_until_parked();
    assert_eq!(tab.read_with(cx, |tab, _| tab.tail_len()), 0);
}
