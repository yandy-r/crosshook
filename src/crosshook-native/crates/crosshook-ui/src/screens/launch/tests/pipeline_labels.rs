//! Pipeline node labels stay whole words at every row width (YAN-3236): at
//! 1440×900 with the Library inspector shown, Hero Detail's Launch options body
//! gives the pipeline about 700 px, and "Optimizations" used to break into
//! "Optimizatio" / "ns".

use crosshook_view_model::launch::{PipelineNode, PipelineNodeId as Id, PipelineNodeStatus as S};
use crosshook_widgets::theme::styles::{self, TextRole};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, px, size, Context, FontWeight, IntoElement, ParentElement as _, Pixels, Render,
    Styled as _, TestAppContext, TextRun, Window,
};

use super::super::pipeline::{self, current_step, NodeProbe};

/// Draws the pipeline alone in a row `width` wide.
struct RowHost {
    nodes: Vec<PipelineNode>,
    width: Pixels,
    probe: NodeProbe,
}

impl Render for RowHost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::global(cx).clone();
        div().w(self.width).child(pipeline::pipeline(
            &theme,
            &self.nodes,
            None,
            None,
            Some(&self.probe),
        ))
    }
}

fn node(id: Id, status: S) -> PipelineNode {
    PipelineNode {
        id,
        status,
        detail: None,
        tone: None,
    }
}

/// The Hero Launch options fixture: everything ready but Optimizations, which
/// is the current (semibold) step.
fn hero_nodes() -> Vec<PipelineNode> {
    vec![
        node(Id::Game, S::Configured),
        node(Id::WinePrefix, S::Configured),
        node(Id::Proton, S::Configured),
        node(Id::Trainer, S::Configured),
        node(Id::Optimizations, S::NotConfigured),
        node(Id::Launch, S::NotConfigured),
    ]
}

/// A Steam profile's nodes, the other label set.
fn steam_nodes() -> Vec<PipelineNode> {
    vec![
        node(Id::Game, S::Configured),
        node(Id::Steam, S::Configured),
        node(Id::Trainer, S::Configured),
        node(Id::Optimizations, S::Configured),
        node(Id::Launch, S::NotConfigured),
    ]
}

/// The drawn width of `text` in the label font.
fn shaped_width(window: &Window, theme: &Theme, text: &str, weight: FontWeight) -> Pixels {
    let style = styles::text(theme, TextRole::Body);
    let font = gpui::Font {
        weight,
        ..gpui::font(style.family)
    };
    window
        .text_system()
        .shape_line(
            text.to_owned().into(),
            style.size,
            &[TextRun {
                len: text.len(),
                font,
                color: style.color,
                background_color: None,
                underline: None,
                strikethrough: None,
            }],
            None,
        )
        .width
}

#[gpui::test]
fn pipeline_labels_never_break_mid_word_at_any_row_width(cx: &mut TestAppContext) {
    cx.update(|cx| Theme::set_global(Theme::default(), cx));
    let probe = NodeProbe::default();
    let host_probe = probe.clone();
    let (view, cx) = cx.add_window_view(move |_, _| RowHost {
        nodes: Vec::new(),
        width: px(0.0),
        probe: host_probe,
    });
    cx.simulate_resize(size(px(1440.0), px(900.0)));
    // Every row width from a narrow column up to the desk width, through the
    // ~700 px the Hero body leaves at 1440×900 with the inspector shown.
    let widths = (480..=1200).step_by(4).map(|w| w as f32);
    for nodes in [hero_nodes(), steam_nodes()] {
        let current = current_step(&nodes);
        for width in widths.clone() {
            probe.borrow_mut().clear();
            let drawn = nodes.clone();
            view.update(cx, |host, cx| {
                host.nodes = drawn;
                host.width = px(width);
                cx.notify();
            });
            cx.run_until_parked();
            for (index, node) in nodes.iter().enumerate() {
                let label = node.id.label();
                let weight = if Some(index) == current {
                    FontWeight::SEMIBOLD
                } else {
                    styles::text(&Theme::default(), TextRole::Body).weight
                };
                let widest_word = cx.update(|window, cx| {
                    let theme = Theme::global(cx).clone();
                    label
                        .split(' ')
                        .map(|word| shaped_width(window, &theme, word, weight))
                        .fold(px(0.0), Pixels::max)
                });
                let probed = probe.borrow().get(&node.id).copied().expect("node drawn");
                assert!(
                    probed.label.size.width + px(0.5) >= widest_word,
                    "{label} @ {width}px: label box {:?} is narrower than its widest word \
                     ({widest_word:?}), so the word breaks mid-word",
                    probed.label.size.width,
                );
                assert!(
                    probed.label.left() + px(0.5) >= probed.node.left()
                        && probed.label.right() <= probed.node.right() + px(0.5),
                    "{label} @ {width}px: label {:?} overflows its node {:?}",
                    probed.label,
                    probed.node,
                );
            }
        }
    }
}

#[gpui::test]
fn a_long_status_detail_never_widens_its_node(cx: &mut TestAppContext) {
    cx.update(|cx| Theme::set_global(Theme::default(), cx));
    let probe = NodeProbe::default();
    let host_probe = probe.clone();
    let mut nodes = hero_nodes();
    nodes[0].detail = Some("C:/Games/".repeat(40));
    let width = 700.0;
    let (_view, cx) = cx.add_window_view(move |_, _| RowHost {
        nodes,
        width: px(width),
        probe: host_probe,
    });
    cx.simulate_resize(size(px(1440.0), px(900.0)));
    cx.run_until_parked();
    let probed = probe.borrow();
    let game = probed.get(&Id::Game).expect("game drawn").node;
    let launch = probed.get(&Id::Launch).expect("launch drawn").node;
    assert!(
        game.size.width < px(200.0),
        "the detail widened the Game node to {:?}",
        game.size.width
    );
    assert_eq!(
        game.top(),
        launch.top(),
        "the row wrapped: the detail pushed nodes onto a second row"
    );
}
