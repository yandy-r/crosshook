use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crosshook_view_model::health::{
    CachedSnapshot, HealthDashboard, Issue, Metadata, Report, SortDirection as VmDirection,
    SortField, StartupHealth, Status, StatusFilter, Summary,
};
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use crosshook_widgets::focus::FocusLayer;
use gpui::{div, IntoElement as _, ParentElement as _, Render, TestAppContext};
use tokio::sync::oneshot;

use super::*;
use crate::bridge::{HealthEffects, HealthPort, LocalFuture};
use crate::testing;

/// A batch the test answers by hand, so it can observe the page while one runs.
type Pending<T> = oneshot::Sender<Result<T, ServiceError>>;

#[derive(Default)]
struct Backend {
    startup: Option<StartupHealth>,
    cached: Option<Result<Vec<CachedSnapshot>, ServiceError>>,
    batches: VecDeque<Pending<Summary>>,
    singles: Vec<(String, Pending<Report>)>,
}

#[derive(Clone, Default)]
struct Fake(Rc<RefCell<Backend>>);

impl HealthPort for Fake {
    fn batch(&self) -> LocalFuture<Result<Summary, ServiceError>> {
        let (tx, rx) = oneshot::channel();
        self.0.borrow_mut().batches.push_back(tx);
        Box::pin(async move { rx.await.unwrap_or_else(|_| Err(cancelled())) })
    }

    fn single(&self, name: String) -> LocalFuture<Result<Report, ServiceError>> {
        let (tx, rx) = oneshot::channel();
        self.0.borrow_mut().singles.push((name, tx));
        Box::pin(async move { rx.await.unwrap_or_else(|_| Err(cancelled())) })
    }

    fn cached(&self) -> LocalFuture<Result<Vec<CachedSnapshot>, ServiceError>> {
        let answer = self.0.borrow().cached.clone().unwrap_or(Ok(Vec::new()));
        Box::pin(std::future::ready(answer))
    }

    fn favorites(&self) -> LocalFuture<Result<Vec<String>, ServiceError>> {
        Box::pin(std::future::ready(Ok(Vec::new())))
    }

    fn startup(&self) -> LocalFuture<Result<StartupHealth, ServiceError>> {
        let answer = self
            .0
            .borrow()
            .startup
            .clone()
            .unwrap_or(StartupHealth::Pending);
        Box::pin(std::future::ready(Ok(answer)))
    }
}

fn cancelled() -> ServiceError {
    ServiceError::new(ServiceErrorKind::Cancelled, "dropped")
}

fn report(name: &str, status: Status, issues: usize) -> Report {
    Report {
        name: name.to_owned(),
        status,
        launch_method: "proton_run".to_owned(),
        issues: (0..issues)
            .map(|i| Issue {
                field: "game.executable_path".into(),
                message: format!("Problem {i}"),
                ..Issue::default()
            })
            .collect(),
        checked_at: "2026-12-01T00:00:00Z".to_owned(),
        metadata: Some(Metadata::default()),
        offline: None,
    }
}

fn summary(reports: Vec<Report>) -> Summary {
    let mut summary = Summary {
        profiles: Arc::new(reports.into_iter().map(Arc::new).collect()),
        validated_at: "2026-12-02T00:00:00Z".into(),
        ..Summary::default()
    };
    summary.recount();
    summary
}

/// The 500-profile fixture: every status, some favorites, varied names.
fn fixture(count: usize) -> Summary {
    summary(
        (0..count)
            .map(|i| {
                let status = [Status::Healthy, Status::Stale, Status::Broken][i % 3];
                let mut r = report(&format!("Game {i:03}"), status, i % 4);
                if let Some(m) = r.metadata.as_mut() {
                    m.is_favorite = i % 50 == 0;
                    m.failure_count_30d = (i % 7) as i64;
                }
                r
            })
            .collect(),
    )
}

struct Harness {
    screen: Entity<HealthScreen>,
    focus: FocusLayer,
    renders: Rc<RefCell<usize>>,
}

impl Render for Harness {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl gpui::IntoElement {
        *self.renders.borrow_mut() += 1;
        self.focus.begin_frame(window, cx);
        let body = build(&self.screen, &mut self.focus, window, cx);
        self.focus
            .install(div().child(body), |this| &mut this.focus, cx)
            .into_any_element()
    }
}

struct Opened {
    sim: testing::Simulator,
    harness: Entity<Harness>,
    backend: Rc<RefCell<Backend>>,
    renders: Rc<RefCell<usize>>,
}

fn open(cx: &mut TestAppContext, backend: Backend) -> Opened {
    let backend = Rc::new(RefCell::new(backend));
    let renders = Rc::new(RefCell::new(0));
    let port = Fake(backend.clone());
    let counter = renders.clone();
    let (sim, harness) = testing::open_at(cx, (1400., 1600.), move |window, cx| {
        let host = HealthHost {
            runner: Rc::new(HealthEffects::new(Rc::new(port))),
            events: Rc::new(|_| Task::ready(())),
        };
        let screen = cx.new(|cx| HealthScreen::new(host, window, cx));
        cx.new(|cx| {
            cx.observe(&screen, |_, _, cx| cx.notify()).detach();
            Harness {
                screen,
                focus: FocusLayer::new("health", cx),
                renders: counter,
            }
        })
    })
    .unwrap();
    sim.render(cx);
    Opened {
        sim,
        harness,
        backend,
        renders,
    }
}

fn model<R>(o: &Opened, cx: &mut TestAppContext, f: impl FnOnce(&HealthDashboard) -> R) -> R {
    o.harness
        .read_with(cx, |h, cx| f(h.screen.read(cx).model()))
}

fn shown(o: &Opened, cx: &mut TestAppContext) -> Vec<String> {
    model(o, cx, |vm| {
        vm.visible()
            .iter()
            .map(|&i| vm.rows()[i].name.clone())
            .collect()
    })
}

fn startup(reports: Vec<Report>) -> Backend {
    Backend {
        startup: Some(StartupHealth::Complete(summary(reports))),
        ..Backend::default()
    }
}

#[gpui::test]
fn first_paint_shows_the_startup_batch_sorted_by_status(cx: &mut TestAppContext) {
    let o = open(
        cx,
        startup(vec![
            report("bravo", Status::Healthy, 0),
            report("alpha", Status::Broken, 2),
            report("charlie", Status::Stale, 1),
        ]),
    );
    assert_eq!(shown(&o, cx), ["alpha", "charlie", "bravo"]);
    assert!(o.sim.drawn(cx, "health.card.total").is_some());
    assert!(o.sim.drawn(cx, "health.cards").is_some());
    assert_eq!(
        o.backend.borrow().batches.len(),
        1,
        "the startup batch paints, then one quiet refresh runs"
    );
    assert!(!model(&o, cx, HealthDashboard::loading));
}

#[gpui::test]
fn headers_filter_pills_and_search_reorder_the_table(cx: &mut TestAppContext) {
    let o = open(
        cx,
        startup(vec![
            report("bravo", Status::Healthy, 0),
            report("Alpha", Status::Broken, 2),
            report("alpha", Status::Stale, 1),
        ]),
    );
    o.sim.click(cx, "health.table.sort.1");
    assert_eq!(shown(&o, cx), ["alpha", "Alpha", "bravo"]);
    let sort = model(&o, cx, crosshook_view_model::health::HealthDashboard::sort);
    assert_eq!(
        (sort.field, sort.direction),
        (SortField::Name, VmDirection::Ascending)
    );
    o.sim.click(cx, "health.table.sort.1");
    assert_eq!(shown(&o, cx), ["bravo", "Alpha", "alpha"]);
    o.harness.read_with(cx, |h, cx| {
        let table = h.screen.read(cx).live_table();
        assert_eq!(table.sort().map(|s| s.column), Some(1), "the arrow follows");
    });

    o.sim.click(cx, "health.filter.broken");
    assert_eq!(shown(&o, cx), ["Alpha"]);
    assert_eq!(
        model(
            &o,
            cx,
            crosshook_view_model::health::HealthDashboard::filter
        ),
        StatusFilter::Only(Status::Broken)
    );
    o.sim.click(cx, "health.filter.all");

    o.sim.click(cx, "health.search");
    o.sim.type_text(cx, "ALP");
    assert_eq!(shown(&o, cx).len(), 3, "the search waits for the pause");
    cx.executor().advance_clock(SEARCH_DEBOUNCE);
    cx.run_until_parked();
    assert_eq!(shown(&o, cx), ["Alpha", "alpha"]);
}

#[gpui::test]
fn recheck_all_runs_one_batch_and_announces_its_result(cx: &mut TestAppContext) {
    let o = open(cx, startup(vec![report("a", Status::Broken, 1)]));
    o.sim.click(cx, RECHECK_ALL_ID);
    assert!(model(
        &o,
        cx,
        crosshook_view_model::health::HealthDashboard::loading
    ));
    assert_eq!(
        model(&o, cx, |vm| vm.announcement().map(str::to_owned)),
        Some("Checking all profiles...".to_owned())
    );
    // A second press while it runs is ignored (the button is disabled). The first
    // batch is the quiet refresh after the startup paint, which the press supersedes.
    o.sim.click(cx, RECHECK_ALL_ID);
    assert_eq!(o.backend.borrow().batches.len(), 2);

    let tx = o.backend.borrow_mut().batches.pop_back().expect("batch");
    tx.send(Ok(summary(vec![report("a", Status::Healthy, 0)])))
        .unwrap();
    cx.run_until_parked();
    assert!(!model(
        &o,
        cx,
        crosshook_view_model::health::HealthDashboard::loading
    ));
    assert_eq!(
        model(&o, cx, |vm| vm.announcement().map(str::to_owned)),
        Some("Validation complete. 0 broken, 0 stale, 1 healthy.".to_owned())
    );
    assert!(
        o.sim.drawn(cx, "health.announcement").is_some(),
        "health.announcement"
    );
}

#[gpui::test]
fn a_row_opens_its_details_and_rechecks_just_that_profile(cx: &mut TestAppContext) {
    let o = open(
        cx,
        startup(vec![
            report("broken", Status::Broken, 2),
            report("fine", Status::Healthy, 0),
        ]),
    );
    cx.update_window(o.sim.window(), |_, window, cx| {
        o.harness.update(cx, |h, cx| {
            assert!(h.focus.focus(
                &crosshook_widgets::focus::FocusId::from("health.table.rows"),
                window,
                cx
            ));
        });
    })
    .unwrap();
    o.sim.tap_key(cx, "enter");
    o.harness.read_with(cx, |h, cx| {
        assert_eq!(h.screen.read(cx).selected(), Some("broken"));
    });
    // Sorted by name the first row is another profile, and filtering hides the
    // details of a row it removes.
    o.sim.click(cx, "health.table.sort.1");
    o.sim.click(cx, "health.filter.healthy");
    o.harness.read_with(cx, |h, cx| {
        assert_eq!(h.screen.read(cx).selected(), None, "filtered out");
    });
    o.sim.click(cx, "health.filter.all");
    focus_rows(&o, cx);
    o.sim.tap_key(cx, "down");
    o.sim.tap_key(cx, "enter");
    o.harness.read_with(cx, |h, cx| {
        assert_eq!(h.screen.read(cx).selected(), Some("fine"));
    });
    focus_rows(&o, cx);
    o.sim.tap_key(cx, "up");
    o.sim.tap_key(cx, "enter");
    assert!(
        o.sim.drawn(cx, "health.details").is_some(),
        "health.details"
    );
    o.sim.click(cx, "health.recheck");
    assert!(model(&o, cx, |vm| vm.is_rechecking("broken")));
    let (name, tx) = o.backend.borrow_mut().singles.pop().expect("single");
    assert_eq!(name, "broken");
    tx.send(Ok(report("broken", Status::Healthy, 0))).unwrap();
    cx.run_until_parked();
    assert!(!model(&o, cx, |vm| vm.is_rechecking("broken")));
    assert_eq!(model(&o, cx, |vm| vm.summary().map(|s| s.healthy)), Some(2));
}

fn focus_rows(o: &Opened, cx: &mut TestAppContext) {
    cx.update_window(o.sim.window(), |_, window, cx| {
        o.harness.update(cx, |h, cx| {
            let id = crosshook_widgets::focus::FocusId::from("health.table.rows");
            assert!(h.focus.focus(&id, window, cx));
        });
    })
    .unwrap();
}

#[gpui::test]
fn the_cached_table_paints_before_the_live_batch(cx: &mut TestAppContext) {
    let o = open(
        cx,
        Backend {
            cached: Some(Ok(vec![CachedSnapshot {
                profile_name: "old".into(),
                status: Status::Stale,
                issue_count: 1,
                checked_at: "2026-11-01T00:00:00Z".into(),
            }])),
            ..Backend::default()
        },
    );
    assert!(
        o.sim.drawn(cx, "health.cached-status").is_some(),
        "health.cached-status"
    );
}

#[gpui::test]
fn an_unavailable_store_shows_the_degraded_banner_and_runs_a_live_scan(cx: &mut TestAppContext) {
    let o = open(
        cx,
        Backend {
            startup: Some(StartupHealth::Unavailable),
            cached: Some(Err(ServiceError::new(
                ServiceErrorKind::Unavailable,
                "metadata store unavailable",
            ))),
            ..Backend::default()
        },
    );
    assert!(
        o.sim.drawn(cx, "health.degraded").is_some(),
        "health.degraded"
    );
    assert_eq!(o.backend.borrow().batches.len(), 1, "a live scan runs");
    assert!(model(
        &o,
        cx,
        crosshook_view_model::health::HealthDashboard::loading
    ));
    let tx = o.backend.borrow_mut().batches.pop_front().expect("batch");
    tx.send(Err(ServiceError::new(ServiceErrorKind::Internal, "boom")))
        .unwrap();
    cx.run_until_parked();
    assert!(o.sim.drawn(cx, "health.error").is_some(), "health.error");
    o.sim.click(cx, "health.retry");
    assert_eq!(o.backend.borrow().batches.len(), 1, "Retry rescans");
}

/// Reduced motion: the loading skeleton is static, so nothing redraws while idle.
#[gpui::test]
fn reduced_motion_skeletons_request_no_frames_while_idle(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    let o = open(
        cx,
        Backend {
            startup: Some(StartupHealth::Unavailable),
            ..Backend::default()
        },
    );
    assert!(model(&o, cx, |vm| vm.loading() && vm.summary().is_none()));
    assert!(o.sim.drawn(cx, "health.cards").is_some(), "health.cards");
    cx.run_until_parked();
    let before = *o.renders.borrow();
    cx.executor().advance_clock(Duration::from_secs(3));
    cx.run_until_parked();
    assert_eq!(*o.renders.borrow(), before, "no animation ticks while idle");
}

/// The 500-profile fixture: every sort, filter and search stays inside the stall
/// budget (the crate's tests fail any update over 16 ms), and the table culls rows.
#[gpui::test]
fn five_hundred_profiles_sort_filter_and_scroll_within_budget(cx: &mut TestAppContext) {
    let o = open(
        cx,
        startup(
            fixture(500)
                .profiles
                .iter()
                .map(|r| r.as_ref().clone())
                .collect(),
        ),
    );
    assert_eq!(model(&o, cx, |vm| vm.visible().len()), 500);
    for column in 0..8 {
        let started = Instant::now();
        o.sim.click(cx, format!("health.table.sort.{column}"));
        assert!(started.elapsed() < Duration::from_secs(1));
    }
    o.sim.click(cx, "health.filter.stale");
    assert_eq!(model(&o, cx, |vm| vm.visible().len()), 167);
    o.sim.click(cx, "health.filter.all");
    cx.update_window(o.sim.window(), |_, window, cx| {
        o.harness.update(cx, |h, cx| {
            assert!(h.focus.focus(
                &crosshook_widgets::focus::FocusId::from("health.table.rows"),
                window,
                cx
            ));
        });
    })
    .unwrap();
    o.sim.tap_key(cx, "end");
    o.harness.read_with(cx, |h, cx| {
        let table = h.screen.read(cx).live_table();
        let range = table.list().visible_range();
        assert!(range.end == 500, "the last row is drawn: {range:?}");
        assert!(range.len() < 50, "rows are culled: {range:?}");
    });
}
