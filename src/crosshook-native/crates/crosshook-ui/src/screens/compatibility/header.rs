//! The hub header, the workspace panel and its tab strip (Classic `DashboardPanelSection`).

use crosshook_view_model::compatibility::{Intent, Tab};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::form::{Tab as StripTab, TabStrip};
use crosshook_widgets::parts::{observed, pill, text_line};
use crosshook_widgets::theme::styles::{self, SurfaceKind, TextRole, Tone};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, Entity, InteractiveElement as _, IntoElement as _, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window,
};

use super::CompatibilityScreen;

/// Where Classic's header says profiles live.
const PROFILES_DIRECTORY: &str = "~/.config/crosshook/profiles";
/// Where Classic's header says Proton builds are installed.
const COMPAT_TOOLS_DIRECTORY: &str = "~/.local/share/Steam/compatibilitytools.d";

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

/// The hub: what the page is, the active tab and where the data comes from.
pub(super) fn hub(theme: &Theme, tab: Tab, status: &str, cx: &App) -> AnyElement {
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
        ))
        .child(pill(
            theme,
            "compatibility.pill.tools",
            &format!("Compat tools: {COMPAT_TOOLS_DIRECTORY}"),
            Tone::Neutral,
            cx,
        ));
    Panel::new(
        "compatibility.hub",
        "Compatibility hub",
        "Keep trainer reports and Proton runtimes in the same workflow",
        "Browse community compatibility data and manage installable Proton releases from one \
         dashboard surface without resetting tab-local state.",
    )
    .action(pill(
        theme,
        "compatibility.active",
        &format!("Active: {}", tab.label()),
        Tone::Neutral,
        cx,
    ))
    .body(pills.into_any_element())
    .build(theme)
}

/// The tab strip: "Trainer" and "Proton", the first one the route's default focus.
pub(super) fn tabs(
    screen: &Entity<CompatibilityScreen>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let selected = screen.read(cx).model.tab();
    let weak = screen.downgrade();
    TabStrip::new(
        "compatibility.tab",
        Tab::ALL
            .into_iter()
            .map(|tab| StripTab::new(tab, tab.label()))
            .collect(),
        selected,
    )
    .label("Compatibility sections")
    .on_select(move |tab, _, cx| {
        let tab = *tab;
        _ = weak.update(cx, |screen, cx| screen.send(Intent::SelectTab(tab), cx));
    })
    .build(focus, window, cx)
}

/// The workspace panel around the tab strip and the active tab's body.
pub(super) fn workspace(theme: &Theme, tabs: AnyElement, body: AnyElement) -> AnyElement {
    Panel::new(
        "compatibility.workspace",
        "Workspace",
        "Trainer reports and Proton releases",
        "Switch between compatibility intelligence and runtime catalog management while keeping \
         both panels mounted.",
    )
    .action(tabs)
    .body(body)
    .build(theme)
}
