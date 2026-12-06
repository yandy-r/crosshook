use std::cell::RefCell;
use std::future::ready;

use crosshook_view_model::ServiceErrorKind;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::overlay::CONFIRM_ARM_DELAY;
use gpui::{
    div, AppContext as _, Entity, IntoElement, ParentElement as _, Render, Styled as _,
    TestAppContext, Window,
};

use gpui_kit::test::TestWindowExt;
use tokio::sync::oneshot;

use super::*;
use crate::bridge::profile_history::{FieldChange, UnifiedDiff};
use crate::bridge::{stall, LocalFuture};
use crate::platform::clipboard::MemoryClipboard;
use crate::testing::{open, Simulator};

const HEADER: &str = "@@ -1,2500 +1,2500 @@\n";
const DIFF_ROWS: usize = 5_000;
const TRUNCATED: &str = "config-history.truncated";

#[derive(Default)]
struct FakeHistory {
    comparisons: RefCell<Vec<(i64, Option<i64>, DiffMode)>>,
    marks: RefCell<Vec<i64>>,
    restores: RefCell<Vec<i64>>,
    /// When set, restores wait for this gate before they finish.
    restore_gate: RefCell<Option<oneshot::Receiver<()>>>,
    unavailable: bool,
}

impl ProfileHistoryPort for FakeHistory {
    fn list(&self, profile: String) -> LocalFuture<Result<Vec<Revision>, ServiceError>> {
        assert_eq!(profile, "Example");
        if self.unavailable {
            return Box::pin(ready(Err(ServiceError::new(
                ServiceErrorKind::Unavailable,
                "unavailable",
            ))));
        }
        Box::pin(ready(Ok([2, 1]
            .into_iter()
            .map(|id| Revision {
                id,
                profile_name_at_write: if id == 1 { "Former profile" } else { "Example" }.into(),
                source: "manual_save".into(),
                created_at: "2026-01-01T12:00:00Z".into(),
                restored_from: None,
                known_good: self.marks.borrow().last() == Some(&id),
            })
            .collect())))
    }

    fn diff(
        &self,
        _: String,
        id: i64,
        comparison: Option<i64>,
        mode: DiffMode,
    ) -> LocalFuture<Result<RevisionDiff, ServiceError>> {
        self.comparisons.borrow_mut().push((id, comparison, mode));
        let fields = (mode == DiffMode::Semantic).then(|| {
            vec![FieldChange {
                path: "game.name".into(),
                kind: "Changed",
                before: Some("Before".into()),
                after: Some("A long command argument with spaces. ".repeat(24)),
            }]
        });
        let text = format!("{HEADER}{}", "+changed\n".repeat(DIFF_ROWS - 1));
        Box::pin(ready(Ok(RevisionDiff {
            unified: UnifiedDiff::new(text),
            fields,
            added: DIFF_ROWS - 1,
            removed: 0,
            truncated: true,
            semantic_parse_failed: false,
        })))
    }

    fn mark(&self, _: String, id: i64) -> LocalFuture<Result<(), ServiceError>> {
        self.marks.borrow_mut().push(id);
        Box::pin(ready(Ok(())))
    }

    fn restore(&self, _: String, id: i64) -> LocalFuture<Result<(), ServiceError>> {
        self.restores.borrow_mut().push(id);
        match self.restore_gate.borrow_mut().take() {
            Some(gate) => Box::pin(async move {
                let _ = gate.await;
                Ok(())
            }),
            None => Box::pin(ready(Ok(()))),
        }
    }
}

struct Host {
    panel: Entity<HistoryPanel>,
    overlays: Overlays,
    focus: FocusLayer,
}

impl Render for Host {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let body = self.panel.update(cx, |panel, cx| {
            panel.build_body(&mut self.focus, window, cx)
        });
        let root = div().size_full().child(body).children(self.overlays.render(
            &mut self.focus,
            window,
            cx,
        ));
        let root = self.focus.install(root, |host| &mut host.focus, cx);
        self.overlays.install(root, cx)
    }
}

fn mount(
    cx: &mut TestAppContext,
    service: Rc<FakeHistory>,
    clipboard: Rc<MemoryClipboard>,
) -> (Simulator, Entity<Host>, Entity<HistoryPanel>) {
    cx.update(crosshook_widgets::r#virtual::bind_keys);
    let (sim, host) = open(cx, |window, cx| {
        cx.new(|cx| {
            let overlays = Overlays::new(cx);
            overlays.attach(window, cx, |host: &mut Host| &mut host.focus);
            let panel = cx.new(|cx| {
                HistoryPanel::new(
                    "Example".into(),
                    service,
                    overlays.clone(),
                    clipboard,
                    Rc::new(|_, _| Some(Box::new(|_| {}))),
                    cx,
                )
            });
            Host {
                panel,
                overlays,
                focus: FocusLayer::new("config-history", cx),
            }
        })
    })
    .unwrap();
    let panel = host.read_with(cx, |host, _| host.panel.clone());
    sim.render(cx);
    (sim, host, panel)
}

fn press(sim: &Simulator, host: &Entity<Host>, cx: &mut TestAppContext, id: &str, key: &str) {
    cx.update_window(sim.window(), |_, window, cx| {
        host.update(cx, |host, cx| {
            assert!(host.focus.focus(&id.to_owned().into(), window, cx), "{id}");
        });
    })
    .unwrap();
    sim.tap_key(cx, key);
}

#[gpui::test]
fn selects_compares_collapses_copies_and_marks_known_good(cx: &mut TestAppContext) {
    let service = Rc::new(FakeHistory::default());
    cx.update(|cx| cx.set_global(crosshook_widgets::a11y::snapshot::Recorder::default()));
    let clipboard = Rc::new(MemoryClipboard::default());
    let (sim, host, panel) = mount(cx, service.clone(), clipboard.clone());

    press(&sim, &host, cx, "config-history.timeline", "enter");
    assert_eq!(
        service.comparisons.borrow().as_slice(),
        [(2, Some(1), DiffMode::Unified)]
    );
    assert!(sim.drawn(cx, TRUNCATED).is_some());
    press(&sim, &host, cx, "config-history.diff", "enter");
    assert_eq!(panel.read_with(cx, |p, _| p.diff_rows.count()), 1);
    cx.update(|cx| {
        let (tree, keys) = crosshook_widgets::a11y::snapshot::tree(cx);
        let (_, id) = keys
            .iter()
            .find(|(key, _)| key == "config-history.diff.row.0")
            .unwrap();
        let (_, node) = tree
            .nodes
            .iter()
            .find(|(node_id, _)| node_id == id)
            .unwrap();
        assert_eq!(node.role(), gpui::Role::Button);
        assert_eq!(node.is_expanded(), Some(false));
        assert!(node.supports_action(gpui::AccessibleAction::Click));
    });
    press(&sim, &host, cx, "config-history.diff", "enter");
    assert_eq!(panel.read_with(cx, |p, _| p.diff_rows.count()), DIFF_ROWS);

    press(&sim, &host, cx, "config-history.semantic", "enter");
    assert_eq!(
        service.comparisons.borrow().last(),
        Some(&(2, Some(1), DiffMode::Semantic))
    );
    assert_eq!(panel.read_with(cx, |p, _| p.semantic_rows.count()), 1);
    assert!(
        sim.drawn(cx, "config-history.semantic-row")
            .unwrap()
            .size
            .height
            > px(70.)
    );
    press(&sim, &host, cx, "config-history.copy", "enter");
    cx.update(|cx| {
        let copied = clipboard.read_text(cx).unwrap();
        assert!(copied.starts_with(HEADER));
        assert_eq!(copied.lines().count(), DIFF_ROWS);
    });

    press(&sim, &host, cx, "config-history.unified", "enter");
    assert_eq!(panel.read_with(cx, |p, _| p.diff_rows.count()), DIFF_ROWS);

    cx.update(|cx| crosshook_widgets::a11y::snapshot::clear(cx));
    press(&sim, &host, cx, "config-history.timeline", "down");
    cx.update(|cx| {
        let (tree, keys) = crosshook_widgets::a11y::snapshot::tree(cx);
        let (_, row) = keys
            .iter()
            .find(|(key, _)| key == "config-history.timeline.row.1")
            .unwrap();
        assert_eq!(tree.focus, *row);
        let (_, node) = tree.nodes.iter().find(|(id, _)| id == row).unwrap();
        assert!(node
            .label()
            .is_some_and(|label| label.contains("Former profile")));
        assert_eq!(node.position_in_set(), Some(2));
        assert_eq!(node.size_of_set(), Some(2));
    });
    sim.tap_key(cx, "enter");
    assert_eq!(
        service.comparisons.borrow().last(),
        Some(&(1, None, DiffMode::Unified))
    );
    press(&sim, &host, cx, "config-history.mark", "enter");
    assert_eq!(service.marks.borrow().as_slice(), [1]);
    panel.read_with(cx, |p, _| {
        assert!(p.revisions.as_ref().unwrap().as_ref().unwrap()[1].known_good);
    });
}

#[gpui::test]
fn restore_cancel_keeps_history_open_and_confirm_targets_the_selected_revision(
    cx: &mut TestAppContext,
) {
    let service = Rc::new(FakeHistory::default());
    let (sim, host, _) = mount(cx, service.clone(), Rc::default());

    press(&sim, &host, cx, "config-history.timeline", "enter");
    press(&sim, &host, cx, "config-history.restore", "enter");
    assert_eq!(host.read_with(cx, |h, cx| h.overlays.depth(cx)), 1);
    sim.tap_key(cx, "enter"); // The safe action starts focused.
    assert!(service.restores.borrow().is_empty());
    assert_eq!(host.read_with(cx, |h, cx| h.overlays.depth(cx)), 0);

    press(&sim, &host, cx, "config-history.restore", "enter");
    let cancel = host.read_with(cx, |h, _| h.focus.zones().focused().unwrap().to_string());
    let modal = cancel
        .strip_suffix(".cancel")
        .expect("Cancel is initially focused");
    cx.executor()
        .advance_clock(CONFIRM_ARM_DELAY + std::time::Duration::from_millis(1));
    sim.render(cx);
    press(&sim, &host, cx, &format!("{modal}.confirm"), "enter");
    assert_eq!(service.restores.borrow().as_slice(), [2]);
}

#[gpui::test]
fn focus_stays_on_restore_while_and_after_the_restore_writes(cx: &mut TestAppContext) {
    let (release, gate) = oneshot::channel();
    let service = Rc::new(FakeHistory {
        restore_gate: RefCell::new(Some(gate)),
        ..Default::default()
    });
    let (sim, host, panel) = mount(cx, service.clone(), Rc::default());
    let focused = |cx: &mut TestAppContext| {
        host.read_with(cx, |h, _| {
            h.focus.zones().focused().map(ToString::to_string)
        })
    };

    press(&sim, &host, cx, "config-history.timeline", "enter");
    press(&sim, &host, cx, "config-history.restore", "enter");
    let cancel = focused(cx).unwrap();
    let modal = cancel
        .strip_suffix(".cancel")
        .expect("Cancel is initially focused");
    cx.executor()
        .advance_clock(CONFIRM_ARM_DELAY + std::time::Duration::from_millis(1));
    sim.render(cx);
    press(&sim, &host, cx, &format!("{modal}.confirm"), "enter");
    assert_eq!(service.restores.borrow().as_slice(), [2]);
    assert!(panel.read_with(cx, |p, _| p.is_writing()));

    // The write is still running: focus stays where the user confirmed from.
    sim.render(cx);
    sim.render(cx);
    assert_eq!(focused(cx).as_deref(), Some("config-history.restore"));

    release.send(()).unwrap();
    cx.run_until_parked();
    sim.render(cx);
    assert!(!panel.read_with(cx, |p, _| p.is_writing()));
    assert_eq!(focused(cx).as_deref(), Some("config-history.restore"));
}

#[gpui::test]
fn a_5000_line_diff_scrolls_within_the_frame_budget(cx: &mut TestAppContext) {
    let (sim, host, panel) = mount(cx, Rc::default(), Rc::default());
    press(&sim, &host, cx, "config-history.timeline", "enter");
    let visible = |cx: &mut TestAppContext| panel.read_with(cx, |p, _| p.diff_rows.visible_range());
    assert_eq!(visible(cx).start, 0);
    assert!(visible(cx).len() < 50);
    let position = sim
        .drawn(cx, "config-history.diff-viewport")
        .unwrap()
        .center();
    for dy in [-240.0, -32_000.0, -120_000.0] {
        // The simulator's keystroke helper renders several frames per call.
        // Dispatch a wheel event directly and time exactly one resulting frame.
        cx.update_window(sim.window(), |_, window, cx| {
            stall::time_update("config history scroll frame", || {
                let event = gpui::ScrollEvent {
                    position,
                    delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(dy))),
                    ..Default::default()
                };
                window.dispatch_event(gpui::PlatformInput::Scroll(event), cx);
                window.render_frame(cx);
            });
        })
        .unwrap();
    }
    let range = visible(cx);
    assert_eq!(range.end, DIFF_ROWS);
    assert!(range.len() < 50);
}

#[gpui::test]
fn unavailable_metadata_shows_a_notice_and_never_requests_a_diff(cx: &mut TestAppContext) {
    let service = Rc::new(FakeHistory {
        unavailable: true,
        ..Default::default()
    });
    let (sim, _, _) = mount(cx, service.clone(), Rc::default());
    assert!(sim.drawn(cx, "config-history.unavailable").is_some());
    assert!(service.comparisons.borrow().is_empty());
}

#[test]
fn collapsed_hunks_keep_headers_and_skip_only_their_own_lines() {
    let diff = UnifiedDiff::new("--- α\n+++ β\n@@ -1 +1 @@\n-a\n+b\n@@ -4 +4 @@\n-c\n+d".into());
    let mut hunks = diff::VisibleHunks::default();
    hunks.toggle(&diff, 2);
    assert_eq!(
        (0..hunks.count(&diff))
            .map(hunks.indexer())
            .collect::<Vec<_>>(),
        [0, 1, 2, 5, 6, 7]
    );
    hunks.toggle(&diff, 5);
    assert_eq!(
        (0..hunks.count(&diff))
            .map(hunks.indexer())
            .collect::<Vec<_>>(),
        [0, 1, 2, 5]
    );
    assert_eq!(diff.line(0), "--- α");
    assert_eq!(diff.line(7), "+d");
}
