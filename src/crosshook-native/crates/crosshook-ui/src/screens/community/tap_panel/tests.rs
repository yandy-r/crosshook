use std::cell::RefCell;
use std::future::ready;

use crosshook_view_model::community::taps::{Progress, Snapshot, SyncResult};
use crosshook_view_model::ServiceError;
use crosshook_widgets::focus::FocusLayer;
use futures_util::stream;
use gpui::{div, IntoElement, ParentElement as _, Render, TestAppContext};
use tokio::sync::mpsc::{self, UnboundedSender};

use super::*;
use crate::bridge::LocalFuture;
use crate::testing::{self, Simulator};

#[derive(Default)]
struct State {
    taps: Vec<Tap>,
    offline: bool,
    sync: Option<UnboundedSender<Intent>>,
    cancels: usize,
}

#[derive(Clone, Default)]
struct Fake(Rc<RefCell<State>>);

impl TapPort for Fake {
    fn load(&self) -> LocalFuture<Result<Snapshot, ServiceError>> {
        let state = self.0.borrow();
        Box::pin(ready(Ok(Snapshot {
            taps: state.taps.clone(),
            offline: state.offline,
            catalog_available: false,
        })))
    }

    fn add(&self, tap: Tap) -> LocalFuture<Result<Vec<Tap>, ServiceError>> {
        if tap.url.is_empty() {
            return Box::pin(ready(Err(ServiceError::validation(
                "tap",
                "Enter a repository URL",
            ))));
        }
        let mut state = self.0.borrow_mut();
        state.taps.push(tap);
        Box::pin(ready(Ok(state.taps.clone())))
    }

    fn remove(&self, tap: Tap) -> LocalFuture<Result<Vec<Tap>, ServiceError>> {
        let mut state = self.0.borrow_mut();
        state.taps.retain(|existing| existing != &tap);
        Box::pin(ready(Ok(state.taps.clone())))
    }

    fn sync(&self) -> LocalFuture<Result<StartedSync, ServiceError>> {
        let (tx, rx) = mpsc::unbounded_channel();
        self.0.borrow_mut().sync = Some(tx);
        let state = self.0.clone();
        let feed = stream::unfold(rx, |mut rx| async move { Some((rx.recv().await?, rx)) });
        Box::pin(ready(Ok(StartedSync::scripted(
            "test-sync".to_owned(),
            Rc::new(move || state.borrow_mut().cancels += 1),
            Box::pin(feed),
        ))))
    }
}

struct Harness {
    panel: Entity<TapPanel>,
    focus: FocusLayer,
}

impl Render for Harness {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let body = build_taps(&self.panel, &mut self.focus, window, cx);
        self.focus
            .install(div().child(body), |harness| &mut harness.focus, cx)
    }
}

fn open(cx: &mut TestAppContext, fake: Fake) -> Simulator {
    let (sim, _) = testing::open(cx, |window, cx| {
        let panel = cx.new(|cx| TapPanel::new(Rc::new(fake), window, cx));
        cx.new(|cx| {
            cx.observe(&panel, |_, _, cx| cx.notify()).detach();
            Harness {
                panel,
                focus: FocusLayer::new("community", cx),
            }
        })
    })
    .unwrap();
    sim.render(cx);
    sim
}

#[gpui::test]
fn tap_controls_show_field_errors_and_allow_add_remove_with_a_degraded_catalog(
    cx: &mut TestAppContext,
) {
    let fake = Fake::default();
    let sim = open(cx, fake.clone());
    sim.click(cx, "community.tap.add");
    assert_eq!(
        sim.find(cx, "field-error:community.tap.url").label(),
        Some("Enter a repository URL")
    );

    sim.click(cx, "community.tap.url");
    sim.type_text(cx, "https://example.invalid/community.git");
    sim.tap_key(cx, "enter");
    assert_eq!(fake.0.borrow().taps.len(), 1);
    assert!(sim.try_find(cx, "field-error:community.tap.url").is_none());
    sim.click(cx, "community.tap.remove.0");
    assert!(fake.0.borrow().taps.is_empty());
}

#[gpui::test]
fn sync_progress_and_cancellation_stay_event_driven(cx: &mut TestAppContext) {
    let fake = Fake::default();
    fake.0.borrow_mut().taps.push(Tap {
        url: "https://example.invalid/community.git".into(),
        ..Tap::default()
    });
    let sim = open(cx, fake.clone());
    sim.click(cx, "community.tap.sync");
    let tx = fake.0.borrow().sync.clone().unwrap();
    tx.send(Intent::SyncProgress(Progress {
        current: 1,
        total: Some(3),
        message: Some("Syncing community taps".into()),
    }))
    .unwrap();
    sim.render(cx);
    assert_eq!(
        sim.find(cx, "community.tap.status").label(),
        Some("Syncing community taps (2/3)")
    );

    sim.click(cx, "community.tap.cancel");
    assert_eq!(fake.0.borrow().cancels, 1);
    assert_eq!(
        sim.find(cx, "community.tap.status").label(),
        Some("Cancelling sync")
    );
    tx.send(Intent::SyncFinished(Ok(SyncResult::Cancelled)))
        .unwrap();
    sim.render(cx);
    assert_eq!(
        sim.find(cx, "community.tap.status").label(),
        Some("Sync cancelled")
    );
}
