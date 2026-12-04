use super::*;
use crate::bridge::fixture::{fixture_app, fixture_session};
use crate::bridge::profile_history::tests::{fixture_history, wait_for_editor_name};
use crosshook_view_model::library::{SessionEvent, SessionId};
use crosshook_widgets::a11y::snapshot;
use crosshook_widgets::overlay::CONFIRM_ARM_DELAY;

use super::super::header::KNOWN_GOOD_ID;

#[gpui::test]
fn hero_history_shows_profile_launches_and_refreshes_after_restore(cx: &mut TestAppContext) {
    const BEFORE: &str = "Before restore";
    const AFTER: &str = "Current profile";
    cx.executor().allow_parking();
    cx.update(|cx| cx.set_global(snapshot::Recorder::default()));
    let fixture = fixture_app().unwrap();
    fixture_history(&fixture, BEFORE, AFTER);
    let store = &fixture.app().stores().metadata;
    store
        .record_launch_started(Some("alpha"), "native", None)
        .unwrap();
    store
        .record_launch_started(Some("beta"), "steam_applaunch", None)
        .unwrap();
    let trainer = store
        .record_launch_started(Some("alpha"), "proton_run", None)
        .unwrap();
    let classic = store.query_launch_history_for_profile("alpha", 20).unwrap();
    let session = fixture_session(&fixture).with_synchronous_worker_results();

    let (mut host, harness) = shell_host();
    harness.backend.borrow_mut().profile_cards = Some(cards());
    host.library.as_mut().unwrap().crud = crate::bridge::library_host(&session).crud;
    let production = crate::bridge::hero_host(&session);
    let hero_host = host.hero.as_mut().unwrap();
    hero_host.history = production.history;
    hero_host.known_good = production.known_good;
    let (shell, cx) = open_with_host(cx, host);
    enter_alpha(&shell, cx);
    activate(&shell, cx, EDIT_ID);
    let editor = hero(&shell, cx).read_with(cx, |hero, cx| {
        hero.profile_workspace().unwrap().read(cx).editor().clone()
    });
    wait_for_editor_name(cx, &fixture, &editor, AFTER);

    open_history(&shell, cx);
    assert!(cx.debug_bounds("hero.placeholder").is_none());
    assert!(cx.debug_bounds("hero.history.launch.0").is_some());
    assert!(cx.debug_bounds("hero.history.launch.1").is_some());
    assert!(cx.debug_bounds("hero.history.launch.2").is_none());
    for (index, launch) in classic.iter().enumerate() {
        let label = accessible_label(cx, &format!("hero.history.launch.{index}"));
        assert!(label.ends_with(&format!(" · In progress · {}", launch.launch_method)));
    }
    let trainer_row = classic
        .iter()
        .position(|row| row.operation_id == trainer)
        .unwrap();
    fixture.finish_launch(&trainer, "proton_run");
    harness
        .hero_events
        .send(UiEvent::Session(SessionEvent::Exited {
            session_id: SessionId::new("fixture-trainer"),
            seq: 1,
        }))
        .unwrap();
    settle(cx);
    let finished = accessible_label(cx, &format!("hero.history.launch.{trainer_row}"));
    assert!(
        finished.contains("Succeeded · proton_run · finished"),
        "{finished}"
    );
    assert!(finished.contains("clean exit"), "{finished}");
    focus(&shell, cx, "hero.history.launches");
    assert_eq!(focused(&shell, cx).unwrap(), "hero.history.launches");

    cx.simulate_keystrokes("tab");
    settle(cx);
    assert_eq!(focused(&shell, cx).unwrap(), "config-history.timeline");
    activate(&shell, cx, KNOWN_GOOD_ID);
    assert!(accessible_label(cx, "config-history.timeline.row.0").contains("Known-good"));
    focus(&shell, cx, "config-history.timeline");
    cx.simulate_keystrokes("down enter");
    settle(cx);
    activate(&shell, cx, "config-history.restore");
    let cancel = focused(&shell, cx).unwrap();
    let modal = cancel
        .strip_suffix(".cancel")
        .expect("Cancel is initially focused");
    cx.executor()
        .advance_clock(CONFIRM_ARM_DELAY + Duration::from_millis(1));
    settle(cx);
    activate(&shell, cx, format!("{modal}.confirm"));
    wait_for_editor_name(cx, &fixture, &editor, BEFORE);
    assert_eq!(tab(&shell, cx), Some(HeroTab::History));
    settle(cx);
    let restored = accessible_label(cx, "config-history.timeline.row.0");
    assert!(restored.contains("Restore · from #"), "{restored}");
}

#[gpui::test]
fn hero_history_distinguishes_empty_and_unavailable_launch_data(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let fixture = fixture_app().unwrap();
    let session = fixture_session(&fixture).with_synchronous_worker_results();
    let (mut host, harness) = shell_host();
    let mut history = crate::bridge::hero_host(&session).history.unwrap();
    let available = Rc::new(Cell::new(true));
    let available_to_port = available.clone();
    let launches = history.launches;
    history.launches = Rc::new(move |profile| {
        if available_to_port.get() {
            launches(profile)
        } else {
            Box::pin(ready(Err(ServiceError::new(
                crosshook_view_model::ServiceErrorKind::Unavailable,
                "Fixture metadata store unavailable",
            ))))
        }
    });
    host.hero.as_mut().unwrap().history = Some(history);
    let (shell, cx) = open_with_host(cx, host);
    enter_alpha(&shell, cx);
    open_history(&shell, cx);
    assert!(cx.debug_bounds("hero.history.launch-empty").is_some());
    assert!(cx.debug_bounds("config-history.empty").is_some());

    available.set(false);
    harness.hero_events.send(UiEvent::Resync).unwrap();
    settle(cx);
    assert!(cx.debug_bounds("hero.history.launch-unavailable").is_some());
    assert!(cx.debug_bounds("hero.history.launch-empty").is_none());
    assert!(cx.debug_bounds("config-history.empty").is_some());
}

fn open_history(shell: &Entity<Shell>, cx: &mut VisualTestContext) {
    let history_index = HeroTab::ALL
        .iter()
        .position(|tab| *tab == HeroTab::History)
        .unwrap();
    activate(shell, cx, tab_focus_id(history_index));
    assert_eq!(tab(shell, cx), Some(HeroTab::History));
}

fn activate(shell: &Entity<Shell>, cx: &mut VisualTestContext, id: impl Into<FocusId>) {
    focus(shell, cx, id);
    cx.simulate_keystrokes("enter");
    settle(cx);
}

fn accessible_label(cx: &mut VisualTestContext, key: &str) -> String {
    cx.update(|_, cx| {
        let (update, keys) = snapshot::tree(cx);
        let (_, id) = keys
            .iter()
            .find(|(name, _)| name == key)
            .unwrap_or_else(|| panic!("missing {key}"));
        update
            .nodes
            .iter()
            .find(|(node_id, _)| node_id == id)
            .and_then(|(_, node)| node.label())
            .unwrap_or_else(|| panic!("missing label for {key}"))
            .to_owned()
    })
}
