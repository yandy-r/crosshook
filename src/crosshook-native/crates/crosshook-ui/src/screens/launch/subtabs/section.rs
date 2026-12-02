//! The section card the launch sub-tabs draw, Classic's `DashboardPanelSection`:
//! an eyebrow, a title, a row after the title (status badges), an actions slot in
//! the header (the single autosave chip) and the body.
//!
//! Every part a test or a screen reader needs is an identified element: the card is
//! a region named after its title, status lines are `Status` nodes, errors are
//! `Alert` nodes, and text lines carry their text as the debug selector.

use crosshook_widgets::focus::{A11y, FocusId, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, SurfaceKind, TextRole};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window,
};
use gpui::{prelude::FluentBuilder as _, App};

pub(super) use crate::screens::observe::{observed, text_line};

/// A visually hidden heading (Classic `.crosshook-visually-hidden`): no room on
/// screen, but a `Heading` node with its name for screen readers.
pub(super) fn hidden_heading(id: &'static str, text: &'static str) -> AnyElement {
    observed(
        div()
            .id(id)
            .role(gpui::Role::Heading)
            .aria_label(text)
            .debug_selector(|| format!("hidden:{text}"))
            .absolute()
            .size_0()
            .overflow_hidden(),
    )
}

/// A `Status` line (`role="status"` in Classic): announced politely, named by its text.
pub(super) fn status_line(theme: &Theme, id: &'static str, text: &str) -> AnyElement {
    let line = div()
        .id(id)
        .role(gpui::Role::Status)
        .aria_label(text.to_owned())
        .debug_selector(|| format!("status:{text}"))
        .child(text_line(theme, TextRole::Muted, text));
    observed(line)
}

/// A `role="alert"` message, drawn in the danger colour.
pub(super) fn alert_line(theme: &Theme, id: &'static str, text: &str) -> AnyElement {
    let line = div()
        .id(id)
        .role(gpui::Role::Alert)
        .aria_label(text.to_owned())
        .debug_selector(|| format!("alert:{text}"))
        .child(
            styles::text(theme, TextRole::Body)
                .apply(div())
                .text_color(theme.color(crosshook_widgets::theme::ColorToken::Danger))
                .child(text.to_owned()),
        );
    observed(line)
}

/// A named list (`<ul aria-label>`): `Role::List` with its name; its items are
/// [`list_item`]s.
pub(super) fn list(
    theme: &Theme,
    id: &'static str,
    label: &'static str,
    items: Vec<AnyElement>,
) -> AnyElement {
    observed(
        div()
            .id(id)
            .role(gpui::Role::List)
            .aria_label(label)
            .debug_selector(move || format!("list:{label}"))
            .flex()
            .flex_col()
            .gap(theme.spacing(8.0))
            .children(items),
    )
}

/// One `<li>` of a [`list`], with the Classic feedback item's vertical rhythm.
pub(super) fn list_item(theme: &Theme, id: String, children: Vec<AnyElement>) -> AnyElement {
    div()
        .id(id)
        .role(gpui::Role::ListItem)
        .flex()
        .flex_col()
        .gap(theme.spacing(2.0))
        .children(children)
        .into_any_element()
}

/// Classic's `DashboardPanelSection`: eyebrow, title, the row after the title,
/// the header's actions slot and the body, on an inset surface.
pub(super) struct Section {
    id: &'static str,
    eyebrow: &'static str,
    title: &'static str,
    heading_after: Vec<AnyElement>,
    actions: Option<AnyElement>,
    body: Vec<AnyElement>,
}

impl Section {
    /// A section named `title` with the element id `id`.
    pub(super) fn new(id: &'static str, eyebrow: &'static str, title: &'static str) -> Self {
        Self {
            id,
            eyebrow,
            title,
            heading_after: Vec::new(),
            actions: None,
            body: Vec::new(),
        }
    }

    /// A badge or status row drawn after the title, top-aligned with the actions.
    pub(super) fn heading_after(mut self, element: impl IntoElement) -> Self {
        self.heading_after.push(element.into_any_element());
        self
    }

    /// The header's actions slot (the autosave chip while it has something to say).
    pub(super) fn actions(mut self, element: Option<AnyElement>) -> Self {
        self.actions = element;
        self
    }

    /// Adds to the body.
    pub(super) fn body(mut self, element: impl IntoElement) -> Self {
        self.body.push(element.into_any_element());
        self
    }

    pub(super) fn build(self, theme: &Theme) -> AnyElement {
        let Self {
            id,
            eyebrow,
            title,
            heading_after,
            actions,
            body,
        } = self;
        let heading_group = div()
            .flex()
            .flex_col()
            .gap(theme.spacing(4.0))
            .child(text_line(theme, TextRole::Eyebrow, eyebrow))
            .child(text_line(theme, TextRole::Heading, title))
            .children(heading_after);
        let header = div()
            .flex()
            .flex_wrap()
            .items_start()
            .justify_between()
            .gap(theme.spacing(12.0))
            .child(heading_group.flex_1())
            .children(actions);
        let card = styles::surface(theme, SurfaceKind::Inset)
            .apply(div())
            .id(id)
            .role(gpui::Role::Region)
            .aria_label(title)
            .debug_selector(|| format!("section:{title}"))
            .flex()
            .flex_col()
            .gap(theme.spacing(12.0))
            .child(header)
            .children(body);
        observed(card)
    }
}

/// A compact button registered with the focus layer in [`Zone::Content`],
/// dimmed and inert while `enabled` is false.
#[allow(clippy::too_many_arguments)]
pub(super) fn button(
    theme: &Theme,
    id: FocusId,
    label: &str,
    variant: ButtonVariant,
    enabled: bool,
    on_activate: impl Fn(&mut Window, &mut App) + 'static,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let face = styles::button(theme, variant, ButtonSize::Compact)
        .apply(div())
        .flex()
        .items_center()
        .when(!enabled, |face| face.opacity(0.5))
        .child(label.to_owned());
    Focusable::new(
        id,
        Zone::Content,
        A11y::new(Role::Button, label.to_owned()),
        face,
    )
    .disabled(!enabled)
    .on_activate(on_activate)
    .build(focus, window, cx)
}
