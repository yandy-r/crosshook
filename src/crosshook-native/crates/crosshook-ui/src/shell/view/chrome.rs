//! The sidebar and the header.

use crosshook_widgets::focus::{A11y, Focusable, Role, Zone};
use crosshook_widgets::icons::Icon;
use crosshook_widgets::theme::styles::{self, IconSize, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, px, AnyElement, Div, InteractiveElement as _, IntoElement, ParentElement as _,
    ScrollHandle, StatefulInteractiveElement as _, Styled as _,
};

use super::Shell;
use crate::shell::actions::{NavigateBack, NavigateForward};
use crate::shell::layout::SidebarVariant;
use crate::shell::route::{Route, SidebarSection};

/// Focus ids of the shell's own controls.
pub const BACK_ID: &str = "header.back";
pub const FORWARD_ID: &str = "header.forward";
pub const TOGGLE_SIDEBAR_ID: &str = "nav.toggle-sidebar";

/// Focus id of a route's sidebar entry.
pub fn nav_id(route: Route) -> String {
    format!("nav.{}", route.info().id)
}

/// The sidebar's focusables in Tab order: every route in [`SidebarSection`] order, then the
/// collapse toggle. [`sidebar_frame`] splits the built elements the same way.
pub(super) fn sidebar(shell: &Shell, theme: &Theme, variant: SidebarVariant) -> Vec<Focusable> {
    let current = shell.route();
    let mut items: Vec<Focusable> = SidebarSection::ALL
        .into_iter()
        .flat_map(Route::in_section)
        .map(|route| {
            let me = shell.me.clone();
            let info = route.info();
            Focusable::new(
                nav_id(route),
                Zone::Sidebar,
                A11y::new(Role::Tab, info.nav_label).selected(route == current),
                nav_row(
                    theme,
                    variant,
                    info.nav_icon,
                    info.nav_label,
                    route == current,
                ),
            )
            .on_activate(move |window, cx| {
                me.update(cx, |shell, cx| shell.navigate(route, window, cx))
                    .ok();
            })
        })
        .collect();
    let collapsed = shell.prefs.sidebar_collapsed;
    let (icon, label) = if collapsed {
        (Icon::PanelLeftOpen, "Expand sidebar")
    } else {
        (Icon::PanelLeftClose, "Collapse sidebar")
    };
    let me = shell.me.clone();
    items.push(
        Focusable::new(
            TOGGLE_SIDEBAR_ID,
            Zone::Sidebar,
            A11y::new(Role::Button, label),
            nav_row(theme, variant, icon, label, false),
        )
        .on_activate(move |_, cx| {
            me.update(cx, Shell::toggle_sidebar).ok();
        }),
    );
    items
}

/// One sidebar entry: an icon, plus the label in the full variant.
fn nav_row(
    theme: &Theme,
    variant: SidebarVariant,
    icon: Icon,
    label: &'static str,
    current: bool,
) -> Div {
    let (fg, bg) = if current {
        (ColorToken::AccentStrong, Some(ColorToken::AccentSoft))
    } else {
        (ColorToken::TextMuted, None)
    };
    let row = div()
        .flex()
        .items_center()
        .gap(theme.spacing(12.0))
        .min_h(theme.length(crosshook_widgets::theme::LengthToken::TouchTargetCompact))
        .rounded(theme.scaled(8.0))
        .child(styles::icon(theme, icon, IconSize::Lg, fg));
    let row = match bg {
        Some(bg) => row.bg(theme.color(bg)),
        None => row,
    };
    if variant.shows_labels() {
        row.w(theme.scaled(variant.width() - 32.0))
            .px(theme.spacing(12.0))
            .child(
                styles::text(theme, TextRole::Body)
                    .apply(div())
                    .text_color(theme.color(fg))
                    .child(label),
            )
    } else {
        row.w(theme.scaled(variant.width() - 16.0)).justify_center()
    }
}

/// The sidebar around its built entries: brand, sections, the collections slot, the footer.
/// The brand and the footer stay fixed; the sections and collections scroll when the window is
/// too short for them (a short desk window or a large UI scale).
pub(super) fn sidebar_frame(
    theme: &Theme,
    variant: SidebarVariant,
    built: Vec<AnyElement>,
    scroll_handle: &ScrollHandle,
) -> Div {
    let full = variant.shows_labels();
    let mut built = built.into_iter();
    let mut nav = div().flex().flex_col().gap(theme.spacing(4.0));
    for section in SidebarSection::ALL {
        if section == SidebarSection::Footer {
            continue;
        }
        if let (true, Some(heading)) = (full, section.heading()) {
            nav = nav.child(section_heading(theme, heading));
        }
        nav = nav.children(built.by_ref().take(Route::in_section(section).count()));
    }
    let mut footer = div().flex().flex_col().gap(theme.spacing(4.0));
    footer = footer.children(
        built
            .by_ref()
            .take(Route::in_section(SidebarSection::Footer).count()),
    );
    footer = footer.children(built); // the collapse toggle
    let mut scroll = div()
        .id("sidebar.scroll")
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_y_scroll()
        .track_scroll(scroll_handle)
        .flex()
        .flex_col()
        .items_center()
        .gap(theme.spacing(16.0))
        .child(nav.flex_none());
    if full {
        scroll = scroll.child(collections_slot(theme).flex_none());
    }
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(theme.spacing(16.0))
        .py(theme.spacing(16.0))
        .bg(theme.color(ColorToken::Surface))
        .border_r_1()
        .border_color(theme.color(ColorToken::Border))
        .child(brand(theme, full).flex_none())
        .child(scroll)
        .child(footer.flex_none())
}

fn section_heading(theme: &Theme, heading: &'static str) -> Div {
    styles::text(theme, TextRole::Eyebrow)
        .apply(div())
        .w(theme.scaled(SidebarVariant::Full.width() - 32.0))
        .pt(theme.spacing(8.0))
        .child(heading)
}

fn brand(theme: &Theme, full: bool) -> Div {
    let mark = styles::icon(
        theme,
        Icon::ArtBrandCrosshair,
        IconSize::Lg,
        ColorToken::Accent,
    );
    if !full {
        return div().child(mark);
    }
    div()
        .w(theme.scaled(SidebarVariant::Full.width() - 32.0))
        .flex()
        .items_center()
        .gap(theme.spacing(12.0))
        .child(mark)
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    styles::text(theme, TextRole::Heading)
                        .apply(div())
                        .child("CrossHook"),
                )
                .child(
                    styles::text(theme, TextRole::Caption)
                        .apply(div())
                        .child("Launch, install, and manage profiles"),
                ),
        )
}

/// Where the Library port (M2-01) and Collections (M4-06) put favourites, "Currently Playing"
/// and the user's collections.
fn collections_slot(theme: &Theme) -> Div {
    div()
        .w(theme.scaled(SidebarVariant::Full.width() - 32.0))
        .flex()
        .flex_col()
        .gap(theme.spacing(4.0))
        .child(section_heading(theme, "Collections"))
        .child(
            styles::text(theme, TextRole::Subtle)
                .apply(div())
                .child("No collections yet"),
        )
}

/// The header's focusables: back, then forward.
pub(super) fn header(shell: &Shell, theme: &Theme) -> Vec<Focusable> {
    let history = &shell.history;
    let button = |id: &'static str, icon: Icon, label: &'static str, enabled: bool, back: bool| {
        let me = shell.me.clone();
        let color = if enabled {
            ColorToken::Text
        } else {
            ColorToken::TextSubtle
        };
        let size = theme.length(crosshook_widgets::theme::LengthToken::TouchTargetCompact);
        Focusable::new(
            id,
            Zone::Content,
            A11y::new(Role::Button, label),
            div()
                .size(size)
                .flex()
                .items_center()
                .justify_center()
                .rounded(theme.scaled(8.0))
                .child(styles::icon(theme, icon, IconSize::Md, color)),
        )
        .disabled(!enabled)
        .on_activate(move |window, cx| {
            me.update(cx, |shell, cx| {
                if back {
                    shell.go_back(window, cx);
                } else {
                    shell.go_forward(window, cx);
                }
            })
            .ok();
        })
    };
    vec![
        button(
            BACK_ID,
            Icon::ArrowLeft,
            NavigateBack::LABEL,
            history.can_go_back(),
            true,
        ),
        button(
            FORWARD_ID,
            Icon::ArrowRight,
            NavigateForward::LABEL,
            history.can_go_forward(),
            false,
        ),
    ]
}

/// The header around its built buttons: back and forward, then the route's section and title.
pub(super) fn header_frame(
    theme: &Theme,
    route: Route,
    built: Vec<AnyElement>,
) -> impl IntoElement {
    let info = route.info();
    div()
        .size_full()
        .flex()
        .items_center()
        .gap(theme.spacing(8.0))
        .px(theme.spacing(16.0))
        .border_b_1()
        .border_color(theme.color(ColorToken::Border))
        .children(built)
        .child(
            div()
                .pl(theme.spacing(8.0))
                .flex()
                .items_center()
                .gap(theme.spacing(8.0))
                .child(
                    styles::text(theme, TextRole::Eyebrow)
                        .apply(div())
                        .child(info.eyebrow),
                )
                .child(
                    styles::text(theme, TextRole::Subtle)
                        .apply(div())
                        .child("/"),
                )
                .child(
                    styles::text(theme, TextRole::Heading)
                        .apply(div())
                        .child(info.nav_label),
                ),
        )
        .min_w(px(0.0))
}
