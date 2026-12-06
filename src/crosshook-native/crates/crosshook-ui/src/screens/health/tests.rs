use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crosshook_view_model::health::offline::{HashCheck, OfflineReport, TrainerCatalog};
use crosshook_view_model::health::{
    CachedSnapshot, HealthDashboard, Issue, Metadata, Report, SortDirection as VmDirection,
    SortField, StartupHealth, StartupVersionScan, Status, StatusFilter, Summary,
};
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::overlay::Overlays;
use gpui::{div, IntoElement as _, ParentElement as _, Render, TestAppContext};
use tokio::sync::oneshot;

use super::*;
use crate::bridge::{HealthEffects, HealthPort, LocalFuture};
use crate::platform::clipboard::MemoryClipboard;
use crate::platform::links::LinkOpenError;
use crate::testing;

mod a11y;
mod busy_focus;
mod narrow;
mod offline;

/// A batch the test answers by hand, so it can observe the page while one runs.
type Pending<T> = oneshot::Sender<Result<T, ServiceError>>;

#[derive(Default)]
struct Backend {
    startup: Option<StartupHealth>,
    cached: Option<Result<Vec<CachedSnapshot>, ServiceError>>,
    batches: VecDeque<Pending<Summary>>,
    singles: Vec<(String, Pending<Report>)>,
    versions: Vec<String>,
    offline_cached: Vec<OfflineReport>,
    catalog: TrainerCatalog,
    hashes: Vec<String>,
    hash: Option<Result<HashCheck, ServiceError>>,
    pending_hash: Option<oneshot::Receiver<Result<HashCheck, ServiceError>>>,
    startup_versions: Option<StartupVersionScan>,
    startup_version_reads: usize,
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

    fn check_version(&self, name: String) -> LocalFuture<Result<String, ServiceError>> {
        self.0.borrow_mut().versions.push(name);
        Box::pin(std::future::ready(Ok("matched".to_owned())))
    }

    fn favorites(&self) -> LocalFuture<Result<Vec<String>, ServiceError>> {
        Box::pin(std::future::ready(Ok(Vec::new())))
    }

    fn startup_version_scan(&self) -> LocalFuture<Result<StartupVersionScan, ServiceError>> {
        let mut backend = self.0.borrow_mut();
        backend.startup_version_reads += 1;
        let answer = backend
            .startup_versions
            .unwrap_or(StartupVersionScan::Pending);
        Box::pin(std::future::ready(Ok(answer)))
    }

    fn offline_cached(&self) -> LocalFuture<Result<Vec<OfflineReport>, ServiceError>> {
        Box::pin(std::future::ready(Ok(self
            .0
            .borrow()
            .offline_cached
            .clone())))
    }

    fn startup_offline(&self) -> LocalFuture<Result<bool, ServiceError>> {
        // The startup readiness job is still running: no live scan starts.
        Box::pin(std::future::ready(Ok(false)))
    }

    fn offline_scan(&self) -> LocalFuture<Result<Vec<OfflineReport>, ServiceError>> {
        Box::pin(std::future::ready(Ok(Vec::new())))
    }

    fn trainer_types(&self) -> LocalFuture<Result<TrainerCatalog, ServiceError>> {
        Box::pin(std::future::ready(Ok(self.0.borrow().catalog.clone())))
    }

    fn verify_hash(&self, name: String) -> LocalFuture<Result<HashCheck, ServiceError>> {
        let mut backend = self.0.borrow_mut();
        backend.hashes.push(name);
        if let Some(pending) = backend.pending_hash.take() {
            return Box::pin(async move { pending.await.unwrap_or_else(|_| Err(cancelled())) });
        }
        let answer = backend.hash.clone().unwrap_or_else(|| Err(cancelled()));
        Box::pin(std::future::ready(answer))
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
    overlays: Overlays,
    renders: Rc<RefCell<usize>>,
}

impl Render for Harness {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl gpui::IntoElement {
        *self.renders.borrow_mut() += 1;
        self.focus.begin_frame(window, cx);
        let body = build(&self.screen, &mut self.focus, window, cx);
        let mut root = div().child(body);
        if let Some(layers) = self.overlays.render(&mut self.focus, window, cx) {
            root = root.child(layers);
        }
        let root = self.focus.install(root, |this| &mut this.focus, cx);
        self.overlays.install(root, cx).into_any_element()
    }
}

/// Links the page opened.
#[derive(Default)]
struct UrlLinks(RefCell<Vec<String>>);

impl ExternalLinks for UrlLinks {
    fn open(&self, url: String, _: &mut App) -> LocalFuture<Result<(), LinkOpenError>> {
        self.0.borrow_mut().push(url);
        Box::pin(std::future::ready(Ok(())))
    }
}

struct Opened {
    sim: testing::Simulator,
    harness: Entity<Harness>,
    backend: Rc<RefCell<Backend>>,
    renders: Rc<RefCell<usize>>,
    clipboard: Rc<MemoryClipboard>,
    links: Rc<UrlLinks>,
}

fn open(cx: &mut TestAppContext, backend: Backend) -> Opened {
    open_at(cx, backend, (1400., 1600.))
}

/// [`open`] in a window `size` logical pixels big.
fn open_at(cx: &mut TestAppContext, backend: Backend, size: (f32, f32)) -> Opened {
    let backend = Rc::new(RefCell::new(backend));
    let renders = Rc::new(RefCell::new(0));
    let port = Fake(backend.clone());
    let counter = renders.clone();
    let clipboard = Rc::new(MemoryClipboard::default());
    let links = Rc::new(UrlLinks::default());
    let (host_clipboard, host_links) = (clipboard.clone(), links.clone());
    let (sim, harness) = testing::open_at(cx, size, move |window, cx| {
        let host = HealthHost {
            runner: Rc::new(HealthEffects::new(Rc::new(port))),
            events: Rc::new(|_| Task::ready(())),
            clipboard: host_clipboard,
            links: host_links,
        };
        let overlays = Overlays::new(cx);
        let page_overlays = overlays.clone();
        let screen = cx.new(|cx| HealthScreen::new(host, page_overlays, window, cx));
        cx.new(|cx| {
            overlays.attach(window, cx, |h: &mut Harness| &mut h.focus);
            cx.observe(&screen, |_, _, cx| cx.notify()).detach();
            Harness {
                screen,
                focus: FocusLayer::new("health", cx),
                overlays,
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
        clipboard,
        links,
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

/// A recorder for the shell's links.
#[derive(Default)]
struct Links {
    opened: RefCell<Vec<String>>,
    routes: RefCell<Vec<Route>>,
}

fn link(o: &Opened, cx: &mut TestAppContext, can_open: bool) -> Rc<Links> {
    let links = Rc::new(Links::default());
    let (open, nav) = (links.clone(), links.clone());
    o.harness.update(cx, |h, cx| {
        h.screen.update(cx, |screen, _| {
            screen.set_links(HealthLinks {
                open_profile: Rc::new(move |name, _, _| {
                    open.opened.borrow_mut().push(name.to_owned());
                    can_open
                }),
                navigate: Rc::new(move |route, _, _| nav.routes.borrow_mut().push(route)),
            });
        });
    });
    links
}

fn proton_issue(mut report: Report) -> Report {
    report.issues = vec![Issue {
        field: "steam.proton_path".into(),
        ..Issue::default()
    }];
    report
}

#[gpui::test]
fn panels_toggle_and_show_classic_rollups(cx: &mut TestAppContext) {
    let mut failing = report("crashy", Status::Broken, 1);
    if let Some(m) = failing.metadata.as_mut() {
        m.failure_count_30d = 2;
    }
    let o = open(
        cx,
        startup(vec![failing, report("fine", Status::Healthy, 0)]),
    );
    assert!(o
        .sim
        .drawn(cx, "collapsible-body:health.panel.issues")
        .is_some());
    assert!(o
        .sim
        .drawn(cx, "collapsible-body:health.panel.failures")
        .is_none());
    o.sim.click(cx, "health.panel.failures");
    assert!(o
        .sim
        .drawn(cx, "collapsible-body:health.panel.failures")
        .is_some());
    o.harness.read_with(cx, |h, cx| {
        assert_eq!(h.screen.read(cx).panels_open, [true, true, false, false]);
    });
}

#[gpui::test]
fn check_all_versions_shows_progress_then_rescans(cx: &mut TestAppContext) {
    let o = open(
        cx,
        startup(vec![
            report("a", Status::Healthy, 0),
            report("b", Status::Stale, 1),
        ]),
    );
    let before = o.backend.borrow().batches.len();
    o.sim.click(cx, "health.check-versions");
    cx.run_until_parked();
    assert_eq!(o.backend.borrow().versions, ["b", "a"], "display order");
    assert_eq!(model(&o, cx, HealthDashboard::version_progress), None);
    assert_eq!(
        o.backend.borrow().batches.len(),
        before + 1,
        "then one batch"
    );
    assert!(model(&o, cx, HealthDashboard::loading));
}

#[gpui::test]
fn the_startup_version_scan_shows_progress_then_its_result_from_the_event(cx: &mut TestAppContext) {
    let mut backend = startup(vec![report("a", Status::Healthy, 0)]);
    backend.startup_versions = Some(StartupVersionScan::Running);
    let o = open(cx, backend);
    assert_eq!(
        o.backend.borrow().startup_version_reads,
        1,
        "read once on mount"
    );
    assert_eq!(
        model(&o, cx, HealthDashboard::startup_version_scan),
        Some(StartupVersionScan::Running)
    );
    assert!(o.sim.drawn(cx, "health.version-scan").is_some());

    // No polling: frames alone read nothing.
    o.sim.render(cx);
    o.sim.render(cx);
    assert_eq!(o.backend.borrow().startup_version_reads, 1);

    o.backend.borrow_mut().startup_versions = Some(StartupVersionScan::Complete {
        scanned: 3,
        mismatches: 2,
    });
    let intent = crate::bridge::health_intent(&crate::bridge::UiEvent::StartupJobFinished(
        crate::bridge::StartupJob::VersionScan,
    ))
    .expect("mapped");
    o.harness.update(cx, |h, cx| {
        h.screen.update(cx, |screen, cx| screen.send(intent, cx));
    });
    o.sim.render(cx);
    assert_eq!(o.backend.borrow().startup_version_reads, 2);
    assert_eq!(
        model(&o, cx, HealthDashboard::startup_version_scan),
        Some(StartupVersionScan::Complete {
            scanned: 3,
            mismatches: 2
        })
    );
    assert!(o.sim.drawn(cx, "health.version-scan").is_some());
}

#[gpui::test]
fn fix_opens_the_profile_or_says_why_it_could_not(cx: &mut TestAppContext) {
    let o = open(cx, startup(vec![report("broken", Status::Broken, 1)]));
    let links = link(&o, cx, false);
    focus_rows(&o, cx);
    o.sim.tap_key(cx, "enter");
    o.sim.click(cx, "health.fix");
    assert_eq!(*links.opened.borrow(), ["broken"]);
    assert!(o.sim.drawn(cx, "health.fix-failed").is_some());

    let links = link(&o, cx, true);
    o.sim.click(cx, "health.fix");
    assert_eq!(*links.opened.borrow(), ["broken"]);
    assert!(o.sim.drawn(cx, "health.fix-failed").is_none());
}

#[gpui::test]
fn fix_proton_paths_appears_for_two_profiles_and_opens_the_proton_manager(cx: &mut TestAppContext) {
    let o = open(
        cx,
        startup(vec![
            proton_issue(report("a", Status::Broken, 0)),
            proton_issue(report("b", Status::Broken, 0)),
        ]),
    );
    let links = link(&o, cx, true);
    o.sim.click(cx, "health.fix-proton");
    assert_eq!(*links.routes.borrow(), [Route::ProtonManager]);
}

#[gpui::test]
fn status_cells_show_trends_and_stale_cached_snapshots(cx: &mut TestAppContext) {
    let o = open(
        cx,
        Backend {
            cached: Some(Ok(vec![
                CachedSnapshot {
                    profile_name: "worse".into(),
                    status: Status::Healthy,
                    issue_count: 0,
                    checked_at: "2026-01-01T00:00:00Z".into(),
                },
                CachedSnapshot {
                    profile_name: "same".into(),
                    status: Status::Stale,
                    issue_count: 1,
                    checked_at: chrono::Utc::now().to_rfc3339(),
                },
            ])),
            ..startup(vec![
                report("worse", Status::Broken, 1),
                report("same", Status::Stale, 1),
            ])
        },
    );
    let rows = o.harness.read_with(cx, |h, cx| {
        table::rows(
            h.screen.read(cx).model(),
            chrono::Local::now().fixed_offset(),
        )
    });
    let worse = rows.iter().find(|r| r.report.name == "worse").expect("row");
    assert_eq!(
        worse.trend,
        Some(crosshook_view_model::health::signals::Trend::Up)
    );
    assert!(worse.cached_days.is_some_and(|d| d > 7));
    let same = rows.iter().find(|r| r.report.name == "same").expect("row");
    assert_eq!((same.trend, same.cached_days), (None, None));
}

#[gpui::test]
fn an_empty_library_offers_go_to_library(cx: &mut TestAppContext) {
    let o = open(cx, startup(Vec::new()));
    let tx = o
        .backend
        .borrow_mut()
        .batches
        .pop_front()
        .expect("quiet refresh");
    tx.send(Ok(summary(Vec::new()))).unwrap();
    cx.run_until_parked();
    let links = link(&o, cx, true);
    o.sim.click(cx, "health.go-library");
    assert_eq!(*links.routes.borrow(), [Route::Library]);
}

#[test]
fn the_status_cell_reads_its_trend_and_cache_age() {
    let row = |trend, cached_days| table::HealthRow {
        report: Arc::new(report("x", Status::Broken, 1)),
        trend,
        cached_days,
        offline: None,
    };
    use crosshook_view_model::health::signals::Trend;
    assert_eq!(table::status_cell(&row(None, None)).as_ref(), "✕ Broken");
    assert_eq!(
        table::status_cell(&row(Some(Trend::Up), Some(12))).as_ref(),
        "✕ Broken ↓ (cached 12d ago)"
    );
    assert_eq!(
        table::status_cell(&row(Some(Trend::Down), None)).as_ref(),
        "✕ Broken ↑"
    );
}

#[test]
fn a_snapshot_is_stale_past_seven_whole_days_like_classic() {
    let now = chrono::DateTime::parse_from_rfc3339("2026-12-10T12:00:00Z").unwrap();
    assert_eq!(
        table::stale_days("2026-12-03T00:00:00Z", now),
        Some(7),
        "7.5 days"
    );
    assert_eq!(
        table::stale_days("2026-12-03T12:00:00Z", now),
        None,
        "exactly 7"
    );
    assert_eq!(table::stale_days("not a date", now), Some(8));
}
