//! The hub header and the titled panel the page's parts share.

use crosshook_widgets::parts::{observed, pill, text_line};
use crosshook_widgets::theme::styles::{self, SurfaceKind, TextRole, Tone};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, InteractiveElement as _, IntoElement as _, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _,
};

/// Where the header says profiles live.
const PROFILES_DIRECTORY: &str = "~/.config/crosshook/profiles";

/// A titled panel: an eyebrow, a title and a summary over optional trailing controls, then a
/// body.
pub(super) struct Panel {
    id: &'static str,
    eyebrow: &'static str,
    title: &'static str,
    summary: &'static str,
    actions: Vec<AnyElement>,
    body: Vec<AnyElement>,
}

impl Panel {
    pub(super) fn new(
        id: &'static str,
        eyebrow: &'static str,
        title: &'static str,
        summary: &'static str,
    ) -> Self {
        Self {
            id,
            eyebrow,
            title,
            summary,
            actions: Vec::new(),
            body: Vec::new(),
        }
    }

    /// Adds a control to the header's trailing side.
    pub(super) fn action(mut self, element: AnyElement) -> Self {
        self.actions.push(element);
        self
    }

    /// Adds to the body.
    pub(super) fn body(mut self, element: AnyElement) -> Self {
        self.body.push(element);
        self
    }

    pub(super) fn build(self, theme: &Theme) -> AnyElement {
        let heading = div()
            .flex()
            .flex_col()
            .gap(theme.spacing(4.0))
            .flex_1()
            .min_w(theme.scaled(240.0))
            .child(text_line(theme, TextRole::Eyebrow, self.eyebrow))
            .child(text_line(theme, TextRole::Heading, self.title))
            .child(text_line(theme, TextRole::Muted, self.summary));
        let header = div()
            .flex()
            .flex_wrap()
            .items_start()
            .justify_between()
            .gap(theme.spacing(12.0))
            .child(heading)
            .children(self.actions);
        observed(
            styles::surface(theme, SurfaceKind::Panel)
                .apply(div())
                .id(self.id)
                .role(gpui::Role::Region)
                .aria_label(self.title)
                .flex()
                .flex_col()
                .gap(theme.spacing(12.0))
                .child(header)
                .children(self.body),
        )
    }
}

/// The hub: what the page is and where the data comes from.
pub(super) fn hub(theme: &Theme, status: &str, cx: &App) -> AnyElement {
    let pills = div()
        .flex()
        .flex_wrap()
        .gap(theme.spacing(8.0))
        .child(pill(
            theme,
            "compatibility.pill.status",
            status,
            Tone::Neutral,
            cx,
        ))
        .child(pill(
            theme,
            "compatibility.pill.profiles",
            &format!("Profiles: {PROFILES_DIRECTORY}"),
            Tone::Neutral,
            cx,
        ));
    Panel::new(
        "compatibility.hub",
        "Compatibility hub",
        "Check community trainer reports before you launch",
        "Browse the compatibility reports of your subscribed taps. Install and manage Proton \
         versions in the Proton Manager.",
    )
    .body(pills.into_any_element())
    .build(theme)
}
