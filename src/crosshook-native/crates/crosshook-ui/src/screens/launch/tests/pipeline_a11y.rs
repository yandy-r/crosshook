//! The pipeline diagram in the launch area (YAN-797): its accessible names in the recorded
//! tree (an axe-like audit of the launch section) and its hover tooltips, on a [`LaunchFlow`]
//! that draws the shell's overlay layer.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use crosshook_view_model::launch::{
    LaunchAction, PipelineNode, PipelineNodeId, PipelineNodeStatus,
};
use crosshook_widgets::a11y::snapshot;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::overlay::{Overlays, TOOLTIP_DELAY};
use crosshook_widgets::theme::Theme;
use gpui::accesskit::Role;
use gpui::{
    div, point, px, AppContext as _, Context, Entity, IntoElement, Modifiers, ParentElement as _,
    Pixels, Point, Render, Styled as _, TestAppContext, VisualTestContext, Window,
};

use super::banners::{FakeLaunch, Log, PROFILE};
use crate::a11y_support::{node, record};
use crate::platform::clipboard::{Clipboard, MemoryClipboard};
use crate::screens::a11y_names::{audit, named, recorded};
use crate::screens::console::Console;
use crate::screens::launch::actions;
use crate::screens::launch::flow::{LaunchFlow, LaunchHost};
use crate::screens::launch::pipeline::{self, NodeProbe, PIPELINE_KEY, PIPELINE_LABEL};
use crate::testing::{self, Simulator};

/// One millisecond, the margin around [`TOOLTIP_DELAY`] in the hover tests.
const ONE_MS: Duration = Duration::from_millis(1);

/// The ids of a `proton_run` pipeline, in drawn order.
const PROTON_RUN: [PipelineNodeId; 6] = [
    PipelineNodeId::Game,
    PipelineNodeId::WinePrefix,
    PipelineNodeId::Proton,
    PipelineNodeId::Trainer,
    PipelineNodeId::Optimizations,
    PipelineNodeId::Launch,
];

/// The launch section inside the shell's focus and overlay layers, as Hero Detail draws it.
struct Host {
    flow: Entity<LaunchFlow>,
    focus: FocusLayer,
    overlays: Overlays,
    /// Whether the overlay layer drew anything last frame: with no modal, menu or toast open,
    /// that is the tooltip bubble.
    layer_drawn: Rc<Cell<bool>>,
}

impl Render for Host {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let theme = Theme::global(cx).clone();
        let section = actions::build(&self.flow, &theme, &mut self.focus, window, cx);
        let layer = self.overlays.render(&mut self.focus, window, cx);
        self.layer_drawn.set(layer.is_some());
        let page = div()
            .size_full()
            .flex()
            .flex_col()
            .p(px(16.0))
            .child(section)
            .children(layer);
        let page = self
            .focus
            .install(page, |host: &mut Self| &mut host.focus, cx);
        self.overlays.install(page, cx)
    }
}

struct Opened {
    sim: Simulator,
    flow: Entity<LaunchFlow>,
    probe: NodeProbe,
    layer_drawn: Rc<Cell<bool>>,
}

/// Opens the launch section over the fixture `proton_run` profile with every path set.
fn open(cx: &mut TestAppContext) -> Opened {
    let timeline: Log = Rc::default();
    let launch = FakeLaunch(timeline);
    let layer_drawn = Rc::new(Cell::new(false));
    let seen = layer_drawn.clone();
    let (sim, view) = testing::open_at(cx, (960.0, 600.0), move |window, cx| {
        let overlays = Overlays::new(cx);
        let clipboard: Rc<dyn Clipboard> = Rc::new(MemoryClipboard::default());
        let console = cx.new(|_| Console::new(true, Rc::new(|_, _| {}), clipboard.clone()));
        let host = LaunchHost {
            launch: Rc::new(launch.clone()),
            gate: Rc::new(launch),
            prefix_deps: None,
            events: Rc::new(|_| gpui::Task::ready(())),
            clipboard,
        };
        let flow = cx.new(|cx| LaunchFlow::new(host, console, overlays.clone(), cx));
        cx.new(|cx| {
            overlays.attach(window, cx, |host: &mut Host| &mut host.focus);
            cx.observe(&flow, |_, _, cx| cx.notify()).detach();
            Host {
                flow,
                focus: FocusLayer::new("launch-pipeline", cx),
                overlays,
                layer_drawn: seen,
            }
        })
    })
    .expect("open the launch area");
    let flow = view.read_with(cx, |host, _| host.flow.clone());
    let probe = NodeProbe::default();
    flow.update(cx, |flow, cx| {
        flow.panel()
            .update(cx, |panel, _| panel.set_probe(probe.clone()));
        flow.set_profile(Some(PROFILE), cx);
    });
    cx.run_until_parked();
    sim.render(cx);
    Opened {
        sim,
        flow,
        probe,
        layer_drawn,
    }
}

impl Opened {
    fn nodes(&self, cx: &mut TestAppContext) -> Vec<PipelineNode> {
        self.flow
            .read_with(cx, |flow, cx| flow.panel().read(cx).nodes())
    }

    fn visual(&self, cx: &mut TestAppContext) -> VisualTestContext {
        VisualTestContext::from_window(self.sim.window(), cx)
    }

    /// The centre of node `id` as drawn.
    fn centre(&self, id: PipelineNodeId) -> Point<Pixels> {
        self.probe
            .borrow()
            .get(&id)
            .unwrap_or_else(|| panic!("{id:?} is not drawn"))
            .node
            .center()
    }

    /// Moves the pointer onto node `id`, then lets `wait` pass and draws a frame.
    fn hover(&self, cx: &mut TestAppContext, id: PipelineNodeId, wait: Duration) {
        let at = self.centre(id);
        self.visual(cx)
            .simulate_mouse_move(at, None, Modifiers::none());
        cx.run_until_parked();
        cx.executor().advance_clock(wait);
        cx.run_until_parked();
        self.sim.render(cx);
    }
}

/// Classic: pipeline.spec.ts › launch pipeline visualization › nodes have accessible
/// aria-labels (a `nav` named "Launch pipeline" whose `li`s read "Label: status text").
#[gpui::test]
fn the_pipeline_is_a_named_list_of_named_items(cx: &mut TestAppContext) {
    cx.update(record);
    let o = open(cx);
    let mut vcx = o.visual(cx);
    let nodes = recorded(&mut vcx);

    assert_eq!(
        named(&nodes, PIPELINE_KEY),
        (Role::List, PIPELINE_LABEL.to_owned())
    );
    let items: Vec<_> = nodes
        .iter()
        .filter(|(_, role, _)| *role == Role::ListItem)
        .collect();
    assert_eq!(
        items.len(),
        6,
        "one list item per proton_run node: {items:?}"
    );
    for ((key, role, name), id) in items.iter().zip(PROTON_RUN) {
        assert_eq!(*role, Role::ListItem);
        assert_eq!(key, &pipeline::node_key(id));
        let (label, status) = name.split_once(": ").expect("`Label: status text`");
        assert_eq!(label, id.label());
        assert!(!status.is_empty(), "{key} has a status text: {name:?}");
    }
    // The fixture target sets every path but no optimization, so the names carry the status
    // labels Classic prints.
    let names: Vec<&str> = items.iter().map(|(_, _, name)| name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Game: Ready",
            "Wine Prefix: Ready",
            "Proton: Ready",
            "Trainer: Ready",
            "Optimizations: Not configured",
            "Launch: Not configured",
        ]
    );
}

/// Classic: pipeline.spec.ts › launch pipeline visualization › nodes have accessible
/// aria-labels (the launch pipeline and the Launch Game / Launch Trainer / Dry-run controls
/// beside it): every interactive node of the launch section is named.
#[gpui::test]
fn the_launch_section_passes_the_accessibility_audit(cx: &mut TestAppContext) {
    cx.update(record);
    let o = open(cx);
    let mut vcx = o.visual(cx);
    let report = audit(&mut vcx, Some("launch."));
    assert!(
        report.interactive > 0,
        "the audit saw no control: {report:?}"
    );
    report.assert_clean();
}

/// Classic: pipeline.spec.ts › launch pipeline visualization › tooltip appears on hover for
/// detail-bearing nodes.
///
/// Classic launches the game to reach the two-step waiting state, which gives the trainer node
/// the detail "Waiting"; only nodes with a detail are wrapped in a tooltip, which opens after
/// the hover delay ([`TOOLTIP_DELAY`]) and closes when the pointer leaves.
#[gpui::test]
fn a_detail_bearing_node_shows_its_tooltip_after_the_hover_delay(cx: &mut TestAppContext) {
    let o = open(cx);
    o.flow
        .update(cx, |flow, cx| flow.request_launch(LaunchAction::Game, cx));
    cx.run_until_parked();
    o.sim.render(cx);
    let nodes = o.nodes(cx);
    let trainer = nodes
        .iter()
        .find(|n| n.id == PipelineNodeId::Trainer)
        .expect("a trainer node");
    assert_eq!(trainer.status, PipelineNodeStatus::Active);
    assert_eq!(
        pipeline::tooltip_text(trainer),
        Some("Waiting"),
        "the tooltip says what the node's detail does"
    );
    assert!(!o.layer_drawn.get(), "nothing is open before the hover");

    o.hover(cx, PipelineNodeId::Trainer, TOOLTIP_DELAY - ONE_MS);
    assert!(
        !o.layer_drawn.get(),
        "1 ms short of the delay shows nothing"
    );
    o.hover(cx, PipelineNodeId::Trainer, ONE_MS * 2);
    assert!(o.layer_drawn.get(), "the tooltip bubble is drawn");
    let bubble = o
        .visual(cx)
        .debug_bounds("overlay.tooltip")
        .expect("the bubble is painted");
    assert!(
        bubble.size.width > px(0.) && bubble.size.height > px(0.),
        "{bubble:?}"
    );

    // The pointer leaving hides it.
    o.visual(cx)
        .simulate_mouse_move(point(px(900.), px(580.)), None, Modifiers::none());
    cx.run_until_parked();
    o.sim.render(cx);
    assert!(!o.layer_drawn.get(), "leaving hides the tooltip");
}

/// Classic: pipeline.spec.ts › launch pipeline visualization › tooltip appears on hover for
/// detail-bearing nodes (the other half: a node without a detail has no tooltip trigger).
#[gpui::test]
fn a_node_without_detail_has_no_tooltip(cx: &mut TestAppContext) {
    let o = open(cx);
    o.flow
        .update(cx, |flow, cx| flow.request_launch(LaunchAction::Game, cx));
    cx.run_until_parked();
    o.sim.render(cx);
    let nodes = o.nodes(cx);
    let game = nodes
        .iter()
        .find(|n| n.id == PipelineNodeId::Game)
        .expect("a game node");
    assert_eq!(game.status, PipelineNodeStatus::Complete);
    assert_eq!(pipeline::tooltip_text(game), None);

    o.hover(cx, PipelineNodeId::Game, TOOLTIP_DELAY * 4);
    assert!(
        !o.layer_drawn.get(),
        "a node without detail never opens one"
    );
}

/// Classic: pipeline.spec.ts › launch pipeline visualization › nodes have accessible
/// aria-labels (the untrusted-text half: a node's detail carries preview text, such as an
/// executable or Proton name, so the name and the drawn line are flattened to one bounded
/// line without line breaks or bidirectional overrides).
#[gpui::test]
fn a_hostile_node_detail_cannot_break_the_accessible_name(cx: &mut TestAppContext) {
    let hostile = |id, detail: String| PipelineNode {
        id,
        status: PipelineNodeStatus::Error,
        detail: Some(detail),
        tone: None,
    };
    let nodes = [
        hostile(
            PipelineNodeId::Game,
            "evil\nProton: Done\u{202e}exe.".to_owned(),
        ),
        hostile(PipelineNodeId::WinePrefix, "x".repeat(1_000)),
    ];
    let (update, keys) = cx.update(|cx| {
        testing::initialize(cx);
        record(cx);
        let theme = Theme::global(cx).clone();
        _ = pipeline::pipeline_recorded(&theme, &nodes, None, None, None, cx);
        snapshot::tree(cx)
    });
    let name_of = |id| {
        node(&update, &keys, &pipeline::node_key(id))
            .and_then(|node| node.label())
            .unwrap_or_else(|| panic!("{id:?} is recorded and named"))
            .to_owned()
    };

    let game = name_of(PipelineNodeId::Game);
    assert_eq!(game, "Game: evil Proton: Done exe.");
    assert!(!game.contains(['\n', '\u{202e}']), "{game:?}");
    assert_eq!(game, pipeline::node_name(&nodes[0]));
    assert_eq!(
        format!("Game: {}", pipeline::drawn_status_text(&nodes[0])),
        game,
        "the drawn line and the name agree"
    );

    let long = name_of(PipelineNodeId::WinePrefix);
    let status = long.strip_prefix("Wine Prefix: ").expect("`Label: status`");
    // The 200-character bound, plus the ellipsis that marks the cut.
    assert_eq!(status.chars().count(), 201, "bounded: {status:?}");
    assert!(long.ends_with('…'), "cut with an ellipsis");
}
