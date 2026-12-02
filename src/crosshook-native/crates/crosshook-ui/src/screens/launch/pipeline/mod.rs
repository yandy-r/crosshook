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
use crosshook_widgets::theme::styles::{self, IconSize, TextRole};
use crosshook_widgets::theme::{ColorToken, LengthToken, Theme};
use gpui::{
    canvas, div, px, Animation, AnimationExt as _, AnyElement, Bounds, Div, IntoElement,
    ParentElement as _, Pixels, SharedString, Styled as _,
};

pub mod detail;
pub mod motion;

/// Pixel bounds of each drawn node, recorded during prepaint (tests and
/// snapshot probes only).
pub type NodeProbe = Rc<RefCell<BTreeMap<PipelineNodeId, Bounds<Pixels>>>>;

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

/// The line a node shows under its label: its detail, else its status label.
#[must_use]
pub fn node_status_text(node: &PipelineNode) -> &str {
    node.detail
        .as_deref()
        .filter(|detail| !detail.is_empty())
        .unwrap_or(status_label(node.status))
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
pub fn pipeline(
    theme: &Theme,
    nodes: &[PipelineNode],
    pulse: Option<Animation>,
    overlays: Option<&Overlays>,
    probe: Option<&NodeProbe>,
) -> Div {
    let current = current_step(nodes);
    let mut row = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_start()
        .gap(theme.spacing(4.0))
        .w_full();
    for (index, node) in nodes.iter().enumerate() {
        if index > 0 {
            row = row.child(connector(theme, &nodes[index - 1]));
        }
        let drawn = node_element(theme, node, Some(index) == current, pulse.clone(), probe);
        row = row.child(match (overlays, node.detail.as_deref()) {
            (Some(overlays), Some(detail)) if !detail.is_empty() => {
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
    let label = styles::text(theme, TextRole::Body)
        .apply(div())
        .when_current(current)
        .child(node.id.label());
    let status = styles::text(theme, TextRole::Caption)
        .apply(div())
        .text_color(color)
        .truncate()
        .max_w_full()
        .child(node_status_text(node).to_owned());
    let mut element = div()
        .relative()
        .flex()
        .flex_col()
        .items_center()
        .gap(theme.spacing(4.0))
        .flex_1()
        .min_w(theme.spacing(88.0))
        .p(theme.spacing(4.0))
        .rounded(theme.length(LengthToken::RadiusSm))
        .child(indicator)
        .child(label)
        .child(status);
    if current {
        element = element.bg(theme.color(ColorToken::AccentSoft));
    }
    if let Some(probe) = probe {
        let probe = probe.clone();
        let id = node.id;
        element = element.child(
            canvas(
                move |bounds, _, _| {
                    probe.borrow_mut().insert(id, bounds);
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        );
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
