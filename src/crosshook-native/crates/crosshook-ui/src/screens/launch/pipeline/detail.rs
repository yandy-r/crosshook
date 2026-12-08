//! The pipeline detail panel (`PipelineDetailPanel.tsx`, `WrapperChain.tsx`,
//! `EnvBreakdown.tsx`): a toggle with the summary line, then the wrapper
//! chain and the environment groups of the dry-run preview.

use crosshook_view_model::launch::pipeline_detail::{
    env_groups, summary_meta, wrapper_chain, EnvGroup, WrapperChainItem,
};
use crosshook_view_model::launch::LaunchPreview;
use crosshook_widgets::icons::Icon;
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{
    self, ButtonSize, ButtonVariant, IconSize, SurfaceKind, TextRole,
};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{div, AnyElement, Div, InteractiveElement as _, ParentElement as _, Styled as _};

/// What the detail panel shows for one preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetailModel {
    /// Env-var, wrapper and umu counts for the toggle.
    pub summary: String,
    /// The wrapper chain; `None` when the preview has no wrapper details.
    pub chain: Option<Vec<WrapperChainItem>>,
    /// Environment groups, in display order.
    pub groups: Vec<EnvGroup>,
    /// Directive error shown when no environment could be resolved.
    pub directives_error: Option<String>,
}

impl DetailModel {
    /// Derives the panel from `preview`.
    #[must_use]
    pub fn new(preview: &LaunchPreview) -> Self {
        let groups = env_groups(preview);
        let chain = wrapper_chain(preview);
        let summary = summary_meta(&groups, chain.as_deref(), preview.umu_decision.as_ref());
        let directives_error = preview
            .directives_error
            .clone()
            .filter(|error| !error.is_empty() && preview.environment.is_none());
        Self {
            summary,
            chain,
            groups,
            directives_error,
        }
    }
}

/// Clipboard status line after copying `group` (Classic `EnvBreakdown`).
#[must_use]
pub fn copied_status(group: &EnvGroup) -> String {
    let n = group.vars.len();
    format!(
        "Copied {n} {} variable{}.",
        group.label,
        if n == 1 { "" } else { "s" }
    )
}

/// Longest drawn piece of preview text (env values, reasons, errors).
const MAX_DRAWN: usize = 240;
/// Most variables drawn per group; Copy still copies them all.
const MAX_DRAWN_VARS: usize = 200;

/// Preview text as drawn: one line, no control or invisible characters, bounded.
fn drawn(text: &str) -> String {
    one_line(text, MAX_DRAWN)
}

/// Element id of the toggle.
pub const TOGGLE_ID: &str = "launch.pipeline.detail.toggle";
/// Element id prefix of the group copy buttons (`<prefix>.<index>`).
pub const COPY_PREFIX: &str = "launch.pipeline.detail.copy";

/// The toggle row. `control(face, enabled)` makes the face a control (a focusable button in the
/// launch section); it is disabled, with the dry-run hint, without a preview.
pub fn toggle(
    theme: &Theme,
    model: Option<&DetailModel>,
    open: bool,
    control: impl FnOnce(gpui::Stateful<Div>, bool) -> AnyElement,
) -> Div {
    // The disclosure chevron comes from the embedded icon set, like the node
    // status marks (YAN-2794): a text triangle falls back to a system font.
    let chevron = if open {
        Icon::ChevronDown
    } else {
        Icon::ChevronRight
    };
    let mut face = styles::button(theme, ButtonVariant::Ghost, ButtonSize::Compact)
        .apply(div().id(TOGGLE_ID), model.is_some())
        .flex()
        .items_center()
        .gap(theme.spacing(8.0))
        .child(styles::icon(theme, chevron, IconSize::Sm, ColorToken::Text))
        .child("Pipeline details");
    if let Some(model) = model {
        face = face.child(
            styles::text(theme, TextRole::Caption)
                .apply(div())
                .child(model.summary.clone()),
        );
    } else {
        face = face.opacity(0.5);
    }
    let mut row = div()
        .flex()
        .flex_col()
        .gap(theme.spacing(4.0))
        .child(control(face, model.is_some()));
    if model.is_none() {
        row = row.child(
            styles::text(theme, TextRole::Muted)
                .apply(div())
                .child("Run Dry-run to inspect the pipeline"),
        );
    }
    row
}

/// The open panel: directive error, wrapper chain and environment.
/// `copy(index, face)` makes the Copy button of group `index`; `copy_status` is the last result.
pub fn panel(
    theme: &Theme,
    model: &DetailModel,
    copy_status: Option<&str>,
    mut copy: impl FnMut(usize, gpui::Stateful<Div>) -> AnyElement,
) -> Div {
    let mut panel = styles::surface(theme, SurfaceKind::Inset)
        .apply(div())
        .flex()
        .flex_col()
        .gap(theme.spacing(12.0))
        .p(theme.spacing(12.0));
    if let Some(error) = &model.directives_error {
        panel = panel.child(
            styles::text(theme, TextRole::Body)
                .apply(div())
                .text_color(theme.color(ColorToken::Danger))
                .child(drawn(error)),
        );
    }
    panel = panel.child(heading(theme, "Wrapper chain"));
    panel = panel.child(match &model.chain {
        None => muted(theme, "Wrapper details unavailable for this preview."),
        Some(chain) if chain.is_empty() => muted(theme, "No wrappers for native launches"),
        Some(chain) => chain.iter().fold(
            div().flex().flex_col().gap(theme.spacing(6.0)),
            |list, item| list.child(chain_row(theme, item)),
        ),
    });
    panel = panel.child(heading(theme, "Environment"));
    if model.groups.is_empty() {
        panel = panel.child(muted(theme, "No environment variables."));
    }
    for (index, group) in model.groups.iter().enumerate() {
        let face = styles::button(theme, ButtonVariant::Secondary, ButtonSize::Compact)
            .apply(div().id((COPY_PREFIX, index)), true)
            .flex()
            .items_center()
            .justify_center()
            .child("Copy");
        panel = panel.child(env_group(theme, group, copy(index, face)));
    }
    if let Some(status) = copy_status {
        panel = panel.child(muted(theme, status));
    }
    panel
}

fn heading(theme: &Theme, text: &'static str) -> Div {
    styles::text(theme, TextRole::Heading)
        .apply(div())
        .child(text)
}

fn muted(theme: &Theme, text: &str) -> Div {
    styles::text(theme, TextRole::Muted)
        .apply(div())
        .child(text.to_owned())
}

fn chain_row(theme: &Theme, item: &WrapperChainItem) -> Div {
    let (badge, color) = if item.active {
        ("Active", ColorToken::Success)
    } else {
        ("Inactive", ColorToken::TextSubtle)
    };
    let mut row = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(theme.spacing(8.0))
        .child(
            styles::text(theme, TextRole::Mono)
                .apply(div())
                .child(drawn(&item.token)),
        )
        .child(
            styles::text(theme, TextRole::Caption)
                .apply(div())
                .text_color(theme.color(color))
                .child(badge),
        )
        .child(
            styles::text(theme, TextRole::Muted)
                .apply(div())
                .child(drawn(&item.reason)),
        );
    if let Some(folded) = item.folded_into.as_deref().filter(|f| !f.is_empty()) {
        row = row.child(muted(theme, &drawn(&format!("folded into {folded}"))));
    }
    if let Some(detail) = &item.detail {
        row = row.child(muted(theme, &drawn(detail)));
    }
    row
}

fn env_group(theme: &Theme, group: &EnvGroup, copy: AnyElement) -> Div {
    let n = group.vars.len();
    let header = div()
        .flex()
        .items_center()
        .gap(theme.spacing(8.0))
        .child(
            styles::text(theme, TextRole::Body)
                .apply(div())
                .child(group.label),
        )
        .child(
            styles::text(theme, TextRole::Caption)
                .apply(div())
                .child(format!("{n} var{}", if n == 1 { "" } else { "s" })),
        )
        .child(copy);
    group.vars.iter().take(MAX_DRAWN_VARS).fold(
        div()
            .flex()
            .flex_col()
            .gap(theme.spacing(4.0))
            .child(header),
        |list, var| {
            let value = if group.is_cleared() {
                "unset".to_owned()
            } else {
                drawn(var.value.as_deref().unwrap_or_default())
            };
            list.child(
                div()
                    .flex()
                    .gap(theme.spacing(8.0))
                    .child(
                        styles::text(theme, TextRole::Mono)
                            .apply(div())
                            .child(drawn(&var.key)),
                    )
                    .child(
                        styles::text(theme, TextRole::Muted)
                            .apply(div())
                            .truncate()
                            .child(value),
                    ),
            )
        },
    )
}
