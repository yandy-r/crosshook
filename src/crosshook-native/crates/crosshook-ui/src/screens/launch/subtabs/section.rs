//! The section card the launch sub-tabs draw, Classic's `DashboardPanelSection`:
//! an eyebrow, a title, a row after the title (status badges), an actions slot in
//! the header (the single autosave chip) and the body.
//!
//! Every part a test or a screen reader needs is an identified element: the card is
//! a region named after its title, status lines are `Status` nodes, errors are
//! `Alert` nodes, and text lines carry their text as the debug selector.

use crosshook_widgets::focus::{FocusId, FocusLayer};
use crosshook_widgets::theme::styles::{self, ButtonVariant, SurfaceKind, TextRole};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window,
};

// The shared drawing parts live in the widgets crate (the ProtonDB card draws with them too).
pub(super) use crosshook_widgets::parts::{
    alert_banner, alert_line, banner, button, labelled_button, observed, pill, status_line,
    text_line,
};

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

/// The inline "Profile changed on disk" choice (the Trainer tab's): `body`,
/// then "Keep my changes" and "Reload from disk", which call `resolve` with
/// `true` and `false`. Focus ids `<prefix>.conflict.keep` / `.reload`.
pub(super) fn conflict_choice(
    theme: &Theme,
    prefix: &str,
    body: &str,
    resolve: impl Fn(bool, &mut App) + 'static,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let resolve = std::rc::Rc::new(resolve);
    let mut buttons = Vec::new();
    for (suffix, label, variant, keep_mine) in [
        ("keep", "Keep my changes", ButtonVariant::Primary, true),
        (
            "reload",
            "Reload from disk",
            ButtonVariant::Secondary,
            false,
        ),
    ] {
        let resolve = resolve.clone();
        buttons.push(button(
            theme,
            FocusId::new(format!("{prefix}.conflict.{suffix}")),
            label,
            variant,
            true,
            move |_, cx| resolve(keep_mine, cx),
            focus,
            window,
            cx,
        ));
    }
    let selector = format!("{prefix}.conflict");
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(8.0))
        .debug_selector(move || selector.clone())
        .child(text_line(
            theme,
            TextRole::Heading,
            "Profile changed on disk",
        ))
        .child(text_line(theme, TextRole::Muted, body))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(theme.spacing(8.0))
                .children(buttons),
        )
        .into_any_element()
}

/// The autosave machine targets `profile_name` for a save or reload: when
/// that is not the shown `profile`, the profile was renamed under the tab
/// (the machine followed the rename), so the tab follows it too and the
/// write or reload lands on the profile it now shows.
pub(super) fn follow_rename(profile: &mut Option<String>, profile_name: &str) {
    if profile.is_some() && profile.as_deref() != Some(profile_name) {
        *profile = Some(profile_name.to_owned());
    }
}
