//! The launch pipeline diagram (`LaunchPipeline.tsx`): one node per step,
//! joined by connectors, coloured from theme tokens, with the node detail as
//! a tooltip. Nodes come from `derive_pipeline`; the active node pulses only
//! when motion is allowed ([`motion::pulse`]).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use crosshook_view_model::launch::{
    PipelineNode, PipelineNodeId, PipelineNodeStatus, PipelineTone,
};
use crosshook_widgets::icons::Icon;
use crosshook_widgets::overlay::{Overlays, Tooltip};
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{self, IconSize, TextRole};
use crosshook_widgets::theme::{ColorToken, LengthToken, Theme};
use gpui::{
    canvas, div, px, Animation, AnimationExt as _, AnyElement, App, Bounds, Div,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Role, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _,
};

pub mod detail;
pub mod motion;

/// Pixel bounds of one drawn node and of its label.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ProbedNode {
    /// The whole node (indicator, label and status line).
    pub node: Bounds<Pixels>,
    /// The node's label.
    pub label: Bounds<Pixels>,
}

/// Pixel bounds of each drawn node, recorded during prepaint (tests and
/// snapshot probes only).
pub type NodeProbe = Rc<RefCell<BTreeMap<PipelineNodeId, ProbedNode>>>;

/// An absolutely placed, invisible child that records its parent's bounds
/// into `probe` during prepaint.
fn probe_canvas(
    probe: &NodeProbe,
    id: PipelineNodeId,
    record: fn(&mut ProbedNode, Bounds<Pixels>),
) -> impl IntoElement {
    let probe = probe.clone();
    canvas(
        move |bounds, _, _| record(probe.borrow_mut().entry(id).or_default(), bounds),
        |_, _, _, _| {},
    )
    .absolute()
    .size_full()
}

/// Status mark (Classic `STATUS_ICON`), drawn from the embedded icon set so
/// it renders identically on every system; [`status_label`] stays the
/// accessible name.
#[must_use]
pub const fn status_icon(status: PipelineNodeStatus) -> Icon {
    match status {
        PipelineNodeStatus::Configured | PipelineNodeStatus::Complete => Icon::Check,
        PipelineNodeStatus::NotConfigured => Icon::Minus,
        PipelineNodeStatus::Error => Icon::X,
        PipelineNodeStatus::Active => Icon::Dot,
    }
}

/// Status label (Classic `STATUS_LABEL`).
#[must_use]
pub const fn status_label(status: PipelineNodeStatus) -> &'static str {
    match status {
        PipelineNodeStatus::Configured => "Ready",
        PipelineNodeStatus::NotConfigured => "Not configured",
        PipelineNodeStatus::Error => "Error",
        PipelineNodeStatus::Active => "Running",
        PipelineNodeStatus::Complete => "Done",
    }
}

/// The colour token of a node's status.
#[must_use]
pub const fn status_color(status: PipelineNodeStatus, tone: Option<PipelineTone>) -> ColorToken {
    match (status, tone) {
        (PipelineNodeStatus::Active, Some(PipelineTone::Waiting)) => ColorToken::Warning,
        (PipelineNodeStatus::Active, None) => ColorToken::Accent,
        (PipelineNodeStatus::Configured | PipelineNodeStatus::Complete, _) => ColorToken::Success,
        (PipelineNodeStatus::Error, _) => ColorToken::Danger,
        (PipelineNodeStatus::NotConfigured, _) => ColorToken::TextSubtle,
    }
}

/// The tooltip a node shows on hover: its detail, when it has one (Classic wraps only
/// detail-bearing nodes in a tooltip).
#[must_use]
pub fn tooltip_text(node: &PipelineNode) -> Option<&str> {
    node.detail.as_deref().filter(|detail| !detail.is_empty())
}

/// The line a node shows under its label: its detail, else its status label.
#[must_use]
pub fn node_status_text(node: &PipelineNode) -> &str {
    tooltip_text(node).unwrap_or(status_label(node.status))
}

/// Index of the current step: the live active node, else the first blocking
/// issue, else the launch summary node (Classic `currentStepIndex`).
#[must_use]
pub fn current_step(nodes: &[PipelineNode]) -> Option<usize> {
    nodes
        .iter()
        .position(|n| n.status == PipelineNodeStatus::Active)
        .or_else(|| {
            nodes.iter().position(|n| {
                n.id != PipelineNodeId::Launch
                    && matches!(
                        n.status,
                        PipelineNodeStatus::NotConfigured | PipelineNodeStatus::Error
                    )
            })
        })
        .or_else(|| nodes.iter().position(|n| n.id == PipelineNodeId::Launch))
        .or((!nodes.is_empty()).then_some(0))
}

/// The polite live-region text summarising the pipeline (Classic
/// `announcement`); the host announces it when it changes.
#[must_use]
pub fn announcement(nodes: &[PipelineNode]) -> String {
    let issues: Vec<String> = nodes
        .iter()
        .filter(|n| {
            matches!(
                n.status,
                PipelineNodeStatus::Error
                    | PipelineNodeStatus::NotConfigured
                    | PipelineNodeStatus::Active
            )
        })
        .map(|n| format!("{}: {}", n.id.label(), node_status_text(n)))
        .collect();
    if issues.is_empty() {
        "All pipeline steps configured.".to_owned()
    } else {
        format!("{}.", issues.join(". "))
    }
}

/// The accessible name of the diagram (Classic's `nav` `aria-label`).
pub const PIPELINE_LABEL: &str = "Launch pipeline";

/// The accessible key of the diagram's list; each node's key ([`node_key`]) sits under it.
pub const PIPELINE_KEY: &str = "launch.pipeline";

/// Narrowest a node gets, in unscaled pixels; a longer label widens it.
const NODE_MIN_WIDTH: f32 = 88.0;

/// A node's inner padding, in unscaled pixels.
const NODE_PADDING: f32 = 4.0;

/// Longest status line a node draws or names itself with, in characters.
const MAX_STATUS_CHARS: usize = 200;

/// The status line as drawn: a node's detail carries preview text (executable, prefix and
/// Proton names, issue messages), so it is flattened to one bounded line.
#[must_use]
pub fn drawn_status_text(node: &PipelineNode) -> String {
    one_line(node_status_text(node), MAX_STATUS_CHARS)
}

/// A node's accessible name (Classic's `li` `aria-label`): `Label: status text`, the status
/// text sanitized as drawn.
#[must_use]
pub fn node_name(node: &PipelineNode) -> String {
    format!("{}: {}", node.id.label(), drawn_status_text(node))
}

/// Focus/tooltip key of a node.
#[must_use]
pub fn node_key(id: PipelineNodeId) -> String {
    format!(
        "launch.pipeline.{}",
        id.label().to_lowercase().replace(' ', "-")
    )
}

/// Draws the pipeline. `pulse` animates the active node's indicator (pass
/// [`motion::pulse`]); `overlays` enables the detail tooltips.
///
/// The diagram is a named list of named list items, as Classic's `nav > ol > li`.
pub fn pipeline(
    theme: &Theme,
    nodes: &[PipelineNode],
    pulse: Option<Animation>,
    overlays: Option<&Overlays>,
    probe: Option<&NodeProbe>,
) -> Stateful<Div> {
    build(theme, nodes, pulse, overlays, probe, None)
}

/// [`pipeline`] that also records its accessibility nodes for the tests' audit (the
/// recorder is only set by tests).
pub fn pipeline_recorded(
    theme: &Theme,
    nodes: &[PipelineNode],
    pulse: Option<Animation>,
    overlays: Option<&Overlays>,
    probe: Option<&NodeProbe>,
    cx: &App,
) -> Stateful<Div> {
    build(theme, nodes, pulse, overlays, probe, Some(cx))
}

fn build(
    theme: &Theme,
    nodes: &[PipelineNode],
    pulse: Option<Animation>,
    overlays: Option<&Overlays>,
    probe: Option<&NodeProbe>,
    cx: Option<&App>,
) -> Stateful<Div> {
    let current = current_step(nodes);
    let mut row = div()
        .id(PIPELINE_KEY)
        .role(Role::List)
        .aria_label(PIPELINE_LABEL)
        .flex()
        .flex_row()
        .flex_wrap()
        .items_start()
        .gap(theme.spacing(4.0))
        .w_full();
    #[cfg(any(test, feature = "test-support"))]
    if let Some(cx) = cx {
        crosshook_widgets::a11y::snapshot::record_element(
            PIPELINE_KEY.to_owned(),
            None,
            &row,
            false,
            cx,
        );
    }
    for (index, node) in nodes.iter().enumerate() {
        if index > 0 {
            row = row.child(connector(theme, &nodes[index - 1]));
        }
        let drawn = node_element(
            theme,
            node,
            Some(index) == current,
            pulse.clone(),
            probe,
            cx,
        );
        row = row.child(match (overlays, tooltip_text(node)) {
            (Some(overlays), Some(detail)) => {
                Tooltip::new(node_key(node.id), detail.to_owned()).wrap(overlays, drawn)
            }
            _ => drawn.into_any_element(),
        });
    }
    row
}

fn connector(theme: &Theme, before: &PipelineNode) -> Div {
    let done = matches!(
        before.status,
        PipelineNodeStatus::Configured | PipelineNodeStatus::Complete
    );
    let color = if done {
        ColorToken::Success
    } else {
        ColorToken::BorderMuted
    };
    div()
        .flex_none()
        .mt(theme.spacing(15.0))
        .w(theme.spacing(16.0))
        .h(px(2.0))
        .bg(theme.color(color))
}

fn node_element(
    theme: &Theme,
    node: &PipelineNode,
    current: bool,
    pulse: Option<Animation>,
    probe: Option<&NodeProbe>,
    cx: Option<&App>,
) -> AnyElement {
    let color = theme.color(status_color(node.status, node.tone));
    let indicator = div()
        .flex()
        .items_center()
        .justify_center()
        .size(theme.spacing(32.0))
        .rounded_full()
        .border_2()
        .border_color(color)
        .text_color(color)
        .child(styles::icon(
            theme,
            status_icon(node.status),
            IconSize::Md,
            status_color(node.status, node.tone),
        ));
    let indicator: AnyElement = match pulse {
        Some(animation) if node.status == PipelineNodeStatus::Active => indicator
            .with_animation(
                SharedString::from(format!("{}.pulse", node_key(node.id))),
                animation,
                gpui::Styled::opacity,
            )
            .into_any_element(),
        _ => indicator.into_any_element(),
    };
    // The label never wraps (Classic's `white-space: nowrap`) and carries the
    // node's minimum width, so a node is never narrower than its label: the
    // row wraps whole nodes instead of breaking a label mid-word (YAN-3236).
    let mut label = styles::text(theme, TextRole::Body)
        .apply(div())
        .relative()
        .whitespace_nowrap()
        .text_center()
        .min_w(theme.spacing(NODE_MIN_WIDTH - 2.0 * NODE_PADDING))
        .when_current(current)
        .child(node.id.label());
    if let Some(probe) = probe {
        label = label.child(probe_canvas(probe, node.id, |probed, bounds| {
            probed.label = bounds;
        }));
    }
    let status = styles::text(theme, TextRole::Caption)
        .apply(div())
        .text_color(color)
        .truncate()
        .text_center()
        // Zero intrinsic width: a long detail never widens its node; it fills
        // the node and ellipsizes instead.
        .w_0()
        .min_w_full()
        .child(drawn_status_text(node));
    let mut element = div()
        .id(SharedString::from(node_key(node.id)))
        .role(Role::ListItem)
        .aria_label(node_name(node))
        .relative()
        .flex()
        .flex_col()
        .items_center()
        .gap(theme.spacing(4.0))
        .flex_1()
        .p(theme.spacing(NODE_PADDING))
        .rounded(theme.length(LengthToken::RadiusSm))
        .child(indicator)
        .child(label)
        .child(status);
    #[cfg(not(any(test, feature = "test-support")))]
    let _ = cx;
    #[cfg(any(test, feature = "test-support"))]
    if let Some(cx) = cx {
        crosshook_widgets::a11y::snapshot::record_element(
            node_key(node.id),
            Some(PIPELINE_KEY.to_owned()),
            &element,
            false,
            cx,
        );
    }
    if current {
        element = element.bg(theme.color(ColorToken::AccentSoft));
    }
    if let Some(probe) = probe {
        element = element.child(probe_canvas(probe, node.id, |probed, bounds| {
            probed.node = bounds;
        }));
    }
    element.into_any_element()
}

/// Emphasis for the current step's label.
trait CurrentStep {
    fn when_current(self, current: bool) -> Self;
}

impl CurrentStep for Div {
    fn when_current(self, current: bool) -> Self {
        if current {
            self.font_weight(gpui::FontWeight::SEMIBOLD)
        } else {
            self
        }
    }
}

#[cfg(test)]
mod tests;
