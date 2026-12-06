//! The Trainer tab's Version section inside the real shell (M4-15): the
//! mismatch badge, "Mark as verified" clearing it without a restart, the
//! manual trainer version with validation, event-driven refreshes (no
//! polling) and the metadata-unavailable state.

use std::future::ready;

use tokio::sync::oneshot;

use crosshook_view_model::version::{
    VersionCheck, VersionSnapshot, VersionStatus, METADATA_UNAVAILABLE,
};
use crosshook_view_model::{ServiceError, ServiceErrorKind};

use super::*;
use crate::bridge::{LocalFuture, StartupJob, VersionPort};
use crate::input::gamepad::GamepadIntent;
use crate::platform::clipboard::{Clipboard, MemoryClipboard};
use crate::screens::hero::trainer_tab::TrainerVersion;
use crate::screens::hero::HeroEvent;

#[derive(Default)]
struct VersionBackend {
    unavailable: bool,
    stored: Option<VersionStatus>,
    trainer_version: Option<String>,
    checks: Vec<String>,
    sets: Vec<(String, String)>,
    acks: Vec<String>,
    pending_write: Option<oneshot::Receiver<Result<(), ServiceError>>>,
}

#[derive(Clone, Default)]
struct FakeVersion(Rc<RefCell<VersionBackend>>);

impl VersionPort for FakeVersion {
    fn metadata_available(&self) -> bool {
        !self.0.borrow().unavailable
    }

    fn check(&self, name: String) -> LocalFuture<Result<VersionCheck, ServiceError>> {
        let mut backend = self.0.borrow_mut();
        backend.checks.push(name);
        let snapshot = backend.stored.map(|status| VersionSnapshot {
            steam_app_id: "70".into(),
            steam_build_id: Some("100".into()),
            trainer_version: backend.trainer_version.clone(),
            trainer_file_hash: Some("abc".into()),
            human_game_ver: None,
            status,
            checked_at: "2026-12-01T10:00:00Z".into(),
        });
        let live_status = if snapshot.is_some() {
            VersionStatus::Matched
        } else {
            VersionStatus::Untracked
        };
        Box::pin(ready(Ok(VersionCheck {
            current_build_id: Some("100".into()),
            snapshot,
            live_status,
        })))
    }

    fn set_version(&self, name: String, version: String) -> LocalFuture<Result<(), ServiceError>> {
        let mut backend = self.0.borrow_mut();
        backend.trainer_version = Some(version.clone());
        backend.stored = Some(VersionStatus::Untracked);
        backend.sets.push((name, version));
        write_result(&mut backend)
    }

    fn acknowledge(&self, name: String) -> LocalFuture<Result<(), ServiceError>> {
        let mut backend = self.0.borrow_mut();
        if backend.unavailable {
            return Box::pin(ready(Err(ServiceError::new(
                ServiceErrorKind::Unavailable,
                "metadata database is unavailable",
            ))));
        }
        backend.stored = Some(VersionStatus::Matched);
        backend.acks.push(name);
        write_result(&mut backend)
    }
}

fn write_result(backend: &mut VersionBackend) -> LocalFuture<Result<(), ServiceError>> {
    let pending = backend.pending_write.take();
    Box::pin(async move {
        match pending {
            Some(pending) => pending.await.expect("complete the test write"),
            None => Ok(()),
        }
    })
}

/// The hero shell with `fake` as its version port, opened on alpha's Trainer tab.
fn open_trainer<'a>(
    cx: &'a mut TestAppContext,
    fake: &FakeVersion,
) -> (Entity<Shell>, &'a mut VisualTestContext, Harness) {
    open_trainer_with_clipboard(cx, fake, Some(Rc::new(MemoryClipboard::default())))
}

fn open_trainer_with_clipboard<'a>(
    cx: &'a mut TestAppContext,
    fake: &FakeVersion,
    clipboard: Option<Rc<dyn Clipboard>>,
) -> (Entity<Shell>, &'a mut VisualTestContext, Harness) {
    let (mut host, harness) = shell_host();
    if let Some(hero) = host.hero.as_mut() {
        hero.version = Some(Rc::new(fake.clone()));
        hero.trainer_clipboard = clipboard;
    }
    let (view, cx) = open_with_host(cx, host);
    enter_alpha(&view, cx);
    focus(&view, cx, tab_focus_id(0));
    cx.simulate_keystrokes("right right right");
    settle(cx);
    assert_eq!(tab(&view, cx), Some(HeroTab::Trainer));
    (view, cx, harness)
}

fn section(view: &Entity<Shell>, cx: &mut VisualTestContext) -> Entity<TrainerVersion> {
    hero(view, cx).read_with(cx, |s, cx| s.trainer().read(cx).version().clone())
}

fn shown(view: &Entity<Shell>, cx: &mut VisualTestContext) -> Option<VersionStatus> {
    section(view, cx).read_with(cx, |s, _| s.panel().status())
}

/// Whether the badge with `selector` (`hero.trainer.version.badge:<label>`) is drawn.
fn badge_drawn(cx: &mut VisualTestContext, selector: &'static str) -> bool {
    cx.debug_bounds(selector).is_some()
}

#[derive(Default)]
struct RejectClipboard(RefCell<Vec<String>>);

impl Clipboard for RejectClipboard {
    fn write_text(&self, text: &str, _: &mut gpui::App) {
        self.0.borrow_mut().push(text.to_owned());
    }

    fn read_text(&self, _: &gpui::App) -> Option<String> {
        Some("previous clipboard".to_owned())
    }
}

#[gpui::test]
fn rejected_version_details_copy_shows_retry_after_gamepad_confirm(cx: &mut TestAppContext) {
    let clipboard = Rc::new(RejectClipboard::default());
    let (view, cx, _harness) =
        open_trainer_with_clipboard(cx, &FakeVersion::default(), Some(clipboard.clone()));

    cx.update(|window, _| window.activate_window());
    settle(cx);
    focus(&view, cx, "hero.trainer.version.copy");
    cx.update(|window, cx| Shell::handle_gamepad(GamepadIntent::Confirm, window, cx));
    settle(cx);
    assert_eq!(clipboard.0.borrow().len(), 1);
    assert!(clipboard.0.borrow()[0].contains("Current game build ID: 100"));
    assert!(
        cx.debug_bounds(
            "alert:Could not confirm the copy. If pasting fails, press Enter or click Copy again."
        )
        .is_some(),
        "Copy details reports the unconfirmed write and tells the user how to retry"
    );
}

#[gpui::test]
fn mark_as_verified_clears_the_mismatch_badge_without_a_restart(cx: &mut TestAppContext) {
    let fake = FakeVersion::default();
    fake.0.borrow_mut().stored = Some(VersionStatus::GameUpdated);
    let (view, cx, _harness) = open_trainer(cx, &fake);

    assert_eq!(shown(&view, cx), Some(VersionStatus::GameUpdated));
    assert!(badge_drawn(cx, "hero.trainer.version.badge:Game Updated"));
    assert_eq!(fake.0.borrow().checks, ["alpha"]);
    let emitted = Rc::new(RefCell::new(Vec::new()));
    let sink = emitted.clone();
    let hero_entity = hero(&view, cx);
    let _subscription = cx.update(|_, cx| {
        cx.subscribe(&hero_entity, move |_, event: &HeroEvent, _| {
            if let HeroEvent::VersionWritten(profile) = event {
                sink.borrow_mut().push(profile.clone());
            }
        })
    });

    let (complete, pending) = oneshot::channel();
    fake.0.borrow_mut().pending_write = Some(pending);
    focus(&view, cx, "hero.trainer.version.acknowledge");
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some("hero.trainer.version.acknowledge")
    );
    cx.simulate_keystrokes("enter");
    complete.send(Ok(())).unwrap();
    settle(cx);
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some("hero.trainer.version.copy")
    );

    assert_eq!(fake.0.borrow().acks, ["alpha"]);
    assert_eq!(*emitted.borrow(), ["alpha"], "the shell is told once");
    assert_eq!(shown(&view, cx), Some(VersionStatus::Matched));
    assert!(badge_drawn(cx, "hero.trainer.version.badge:Matched"));
    assert!(!badge_drawn(cx, "hero.trainer.version.badge:Game Updated"));
    assert!(
        cx.debug_bounds("hero.trainer.version.acknowledge")
            .is_none(),
        "the action leaves with the mismatch"
    );
}

#[gpui::test]
fn the_manual_trainer_version_is_validated_then_stored(cx: &mut TestAppContext) {
    let fake = FakeVersion::default();
    let (view, cx, _harness) = open_trainer(cx, &fake);
    assert_eq!(shown(&view, cx), Some(VersionStatus::Untracked));

    focus(&view, cx, "hero.trainer.version.input");
    settle(cx);
    cx.simulate_input(&"x".repeat(65));
    settle(cx);
    let typed = section(&view, cx).read_with(cx, |s, _| s.panel().input().len());
    assert_eq!(typed, 65, "typing reaches the panel");
    cx.simulate_keystrokes("enter");
    settle(cx);
    let error = section(&view, cx).read_with(cx, |s, _| s.panel().input_error().map(str::to_owned));
    assert_eq!(error.as_deref(), Some("Use 64 characters or fewer."));
    assert!(
        fake.0.borrow().sets.is_empty(),
        "nothing reaches the service"
    );

    section(&view, cx).update(cx, |s, cx| {
        s.send(
            crosshook_view_model::version::VersionIntent::InputChanged("  v1.0.2 ".into()),
            cx,
        );
    });
    let (complete, pending) = oneshot::channel();
    fake.0.borrow_mut().pending_write = Some(pending);
    focus(&view, cx, "hero.trainer.version.set");
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some("hero.trainer.version.set")
    );
    cx.simulate_keystrokes("enter");
    complete.send(Ok(())).unwrap();
    settle(cx);
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some("hero.trainer.version.input")
    );
    assert_eq!(
        fake.0.borrow().sets,
        [("alpha".to_owned(), "v1.0.2".to_owned())]
    );
    let (input, notice) = section(&view, cx).read_with(cx, |s, _| {
        (s.panel().input().to_owned(), s.panel().notice())
    });
    assert_eq!(input, "");
    assert_eq!(notice, Some("Trainer version saved."));
    // The set re-read the snapshot.
    assert_eq!(fake.0.borrow().checks.len(), 2);
}

#[gpui::test]
fn set_returns_to_copy_if_the_version_store_becomes_unavailable(cx: &mut TestAppContext) {
    let fake = FakeVersion::default();
    let (view, cx, _) = open_trainer(cx, &fake);
    section(&view, cx).update(cx, |s, cx| {
        s.send(
            crosshook_view_model::version::VersionIntent::InputChanged("v1.0.2".into()),
            cx,
        );
    });
    let (complete, pending) = oneshot::channel();
    fake.0.borrow_mut().pending_write = Some(pending);
    focus(&view, cx, "hero.trainer.version.set");
    cx.simulate_keystrokes("enter");
    settle(cx);
    complete
        .send(Err(ServiceError::new(
            ServiceErrorKind::Unavailable,
            "metadata database is unavailable",
        )))
        .unwrap();
    settle(cx);
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some("hero.trainer.version.copy")
    );
}

#[gpui::test]
fn a_finished_version_scan_refreshes_the_badge_through_the_event_bus(cx: &mut TestAppContext) {
    let fake = FakeVersion::default();
    fake.0.borrow_mut().stored = Some(VersionStatus::Matched);
    let (view, cx, harness) = open_trainer(cx, &fake);
    assert_eq!(fake.0.borrow().checks.len(), 1);

    // Nothing polls: frames alone ask for nothing.
    settle(cx);
    settle(cx);
    assert_eq!(fake.0.borrow().checks.len(), 1);

    fake.0.borrow_mut().stored = Some(VersionStatus::TrainerChanged);
    harness
        .hero_events
        .send(UiEvent::StartupJobFinished(StartupJob::VersionScan))
        .expect("event channel");
    settle(cx);
    assert_eq!(fake.0.borrow().checks.len(), 2);
    assert_eq!(shown(&view, cx), Some(VersionStatus::TrainerChanged));
    assert!(badge_drawn(
        cx,
        "hero.trainer.version.badge:Trainer Changed"
    ));

    // An unrelated startup job does not re-check.
    harness
        .hero_events
        .send(UiEvent::StartupJobFinished(StartupJob::UmuRefresh))
        .expect("event channel");
    settle(cx);
    assert_eq!(fake.0.borrow().checks.len(), 2);
}

#[gpui::test]
fn without_metadata_the_badge_hides_and_the_actions_are_disabled(cx: &mut TestAppContext) {
    let fake = FakeVersion::default();
    {
        let mut backend = fake.0.borrow_mut();
        backend.unavailable = true;
        backend.stored = Some(VersionStatus::GameUpdated);
    }
    let (view, cx, _harness) = open_trainer(cx, &fake);

    assert_eq!(shown(&view, cx), None);
    assert!(!badge_drawn(cx, "hero.trainer.version.badge:Game Updated"));
    assert!(cx
        .debug_bounds("hero.trainer.version.acknowledge")
        .is_none());
    let reason = section(&view, cx).read_with(cx, |s, _| s.panel().disabled_reason());
    assert_eq!(reason, Some(METADATA_UNAVAILABLE));
    assert!(fake.0.borrow().checks.is_empty(), "nothing is called");
}

#[gpui::test]
fn a_profile_change_refreshes_only_the_shown_profile(cx: &mut TestAppContext) {
    let fake = FakeVersion::default();
    fake.0.borrow_mut().stored = Some(VersionStatus::Matched);
    let (_view, cx, harness) = open_trainer(cx, &fake);
    assert_eq!(fake.0.borrow().checks.len(), 1);

    let changed = |names: &[&str]| UiEvent::ProfilesChanged {
        names: names.iter().map(|n| (*n).to_owned()).collect(),
        favorite_only: false,
    };
    harness
        .hero_events
        .send(changed(&["someone-else"]))
        .expect("event channel");
    settle(cx);
    assert_eq!(fake.0.borrow().checks.len(), 1);

    harness
        .hero_events
        .send(changed(&["alpha"]))
        .expect("event channel");
    settle(cx);
    assert_eq!(fake.0.borrow().checks, ["alpha", "alpha"]);
}

#[gpui::test]
fn a_session_exit_re_checks_the_shown_profile(cx: &mut TestAppContext) {
    use crosshook_view_model::library::{SessionEvent, SessionId};

    let fake = FakeVersion::default();
    fake.0.borrow_mut().stored = Some(VersionStatus::Matched);
    let (_view, cx, harness) = open_trainer(cx, &fake);
    assert_eq!(fake.0.borrow().checks.len(), 1);
    // A trainer's exit records a snapshot; its event names no profile.
    harness
        .hero_events
        .send(UiEvent::Session(SessionEvent::Exited {
            session_id: SessionId::new("trainer-1".to_owned()),
            seq: 2,
        }))
        .expect("event channel");
    settle(cx);
    assert_eq!(fake.0.borrow().checks.len(), 2);
}

/// Orca on a real display (YAN-3080): gpui exposes no plain text, so the badge and its kind
/// text are one Status node named "<status>: <kind>", or a screen reader cannot read them.
#[gpui::test]
fn the_version_status_is_a_named_status_for_screen_readers(cx: &mut TestAppContext) {
    cx.update(crate::a11y_support::record);
    let fake = FakeVersion::default();
    fake.0.borrow_mut().stored = Some(VersionStatus::GameUpdated);
    let (_view, cx, _harness) = open_trainer(cx, &fake);
    let nodes = crate::screens::a11y_names::recorded(cx);
    assert_eq!(
        crate::screens::a11y_names::named(&nodes, "hero.trainer.version.status"),
        (
            gpui::accesskit::Role::Status,
            "Game Updated: Version mismatch".to_owned()
        )
    );
}
