//! The sidebar and the header.

use crosshook_view_model::library::LibraryFilter;
use crosshook_widgets::focus::{A11y, Focusable, Role, Zone};
use crosshook_widgets::icons::Icon;
use crosshook_widgets::theme::styles::{self, IconSize, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, px, AnyElement, App, Div, InteractiveElement as _, IntoElement, ParentElement as _,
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
/// Focus id of the sidebar Favorites quick filter (YAN-2790).
pub const FAVORITES_ID: &str = "nav.favorites";
/// Focus id of the sidebar Currently Playing quick filter (YAN-2790).
pub const CURRENTLY_PLAYING_ID: &str = "nav.currently-playing";
/// Number of sidebar quick filters, in Tab order after the Community routes.
pub const QUICK_FILTER_COUNT: usize = 2;

/// Focus id of a route's sidebar entry.
pub fn nav_id(route: Route) -> String {
    format!("nav.{}", route.info().id)
}

/// The sidebar's focusables in Tab order: the Game–Community routes, the
/// Favorites / Currently Playing quick filters, the footer routes, then the
/// collapse toggle. [`sidebar_frame`] splits the built elements the same way.
pub(super) fn sidebar(
    shell: &Shell,
    theme: &Theme,
    variant: SidebarVariant,
    cx: &App,
) -> Vec<Focusable> {
    let current = shell.route();
    let mut items: Vec<Focusable> = Vec::new();
    for section in SidebarSection::ALL {
        if section == SidebarSection::Footer {
            continue;
        }
        for route in Route::in_section(section) {
            let me = shell.me.clone();
            let info = route.info();
            items.push(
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
                }),
            );
        }
    }
    items.extend(quick_filters(shell, theme, variant, cx));
    for route in Route::in_section(SidebarSection::Footer) {
        let me = shell.me.clone();
        let info = route.info();
        items.push(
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
            }),
        );
    }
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

/// The Favorites and Currently Playing quick filters (YAN-2790, Classic
/// `Sidebar.tsx` collections items). Pressed follows the Library filter on
/// the Library route; counts come from the Library view-model, whose
/// Currently Playing set is fed by session events (no polling).
fn quick_filters(
    shell: &Shell,
    theme: &Theme,
    variant: SidebarVariant,
    cx: &App,
) -> Vec<Focusable> {
    let (filter, favorites_count, playing, favorites_available) = match &shell.library {
        Some(library) => {
            let vm = library.read(cx).view_model();
            (
                vm.filter(),
                vm.favorites_count(),
                vm.currently_playing_count(),
                vm.favorites_available(),
            )
        }
        None => (shell.route_state().library_filter, 0, 0, true),
    };
    let on_library = shell.route() == Route::Library;
    let favorites_badge = (favorites_count > 0).then_some(favorites_count);
    let favorites_name = match favorites_badge {
        Some(count) => format!("Favorites ({count})"),
        None => "Favorites".to_owned(),
    };
    let favorites_pressed = on_library && filter == LibraryFilter::Favorites;
    let me = shell.me.clone();
    let favorites = Focusable::new(
        FAVORITES_ID,
        Zone::Sidebar,
        A11y::new(Role::Button, favorites_name).checked(favorites_pressed),
        filter_row(
            theme,
            variant,
            Icon::Heart,
            "Favorites",
            favorites_pressed,
            favorites_badge,
            FAVORITES_ID,
        ),
    )
    .disabled(!favorites_available)
    .on_activate(move |window, cx| {
        me.update(cx, |shell, cx| {
            shell.navigate_to_library_filter(LibraryFilter::Favorites, window, cx);
        })
        .ok();
    });
    let playing_badge = (playing > 0).then_some(playing);
    let playing_name = match playing_badge {
        Some(count) => format!("Currently Playing ({count} running)"),
        None => "Currently Playing".to_owned(),
    };
    let playing_pressed = on_library && filter == LibraryFilter::CurrentlyRunning;
    let me = shell.me.clone();
    let currently_playing = Focusable::new(
        CURRENTLY_PLAYING_ID,
        Zone::Sidebar,
        A11y::new(Role::Button, playing_name).checked(playing_pressed),
        filter_row(
            theme,
            variant,
            Icon::Play,
            "Currently Playing",
            playing_pressed,
            playing_badge,
            CURRENTLY_PLAYING_ID,
        ),
    )
    .on_activate(move |window, cx| {
        me.update(cx, |shell, cx| {
            shell.navigate_to_library_filter(LibraryFilter::CurrentlyRunning, window, cx);
        })
        .ok();
    });
    vec![favorites, currently_playing]
}

/// One quick-filter entry: icon and label like a route row, plus a count
/// badge in the full variant (the accessible name always carries the count).
fn filter_row(
    theme: &Theme,
    variant: SidebarVariant,
    icon: Icon,
    label: &'static str,
    pressed: bool,
    badge: Option<usize>,
    id: &'static str,
) -> Div {
    let (fg, bg) = if pressed {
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
        let row = row
            .w(theme.scaled(variant.width() - 32.0))
            .px(theme.spacing(12.0))
            .child(
                styles::text(theme, TextRole::Body)
                    .apply(div())
                    .text_color(theme.color(fg))
                    .child(label),
            );
        match badge {
            Some(count) => row.child(
                div()
                    .id(gpui::SharedString::from(format!("{id}.badge")))
                    .ml_auto()
                    .px(theme.spacing(6.0))
                    .rounded_full()
                    .bg(theme.color(ColorToken::Accent))
                    .text_color(theme.color(ColorToken::OnAccentStrong))
                    .text_size(theme.scaled(11.0))
                    .child(count.to_string()),
            ),
            None => row,
        }
    } else {
        row.w(theme.scaled(variant.width() - 16.0)).justify_center()
    }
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
    let quick: Vec<AnyElement> = built.by_ref().take(QUICK_FILTER_COUNT).collect();
    let mut footer = div().flex().flex_col().gap(theme.spacing(4.0));
    footer = footer.children(
        built
            .by_ref()
            .take(Route::in_section(SidebarSection::Footer).count()),
    );
    footer = footer.children(built); // the collapse toggle
    let scroll = div()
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
        .child(nav.flex_none())
        .child(collections_frame(theme, variant, quick).flex_none());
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

/// The Collections group: the quick filters in every variant, and in the
/// full variant the heading plus the placeholder for user collections
/// (M4-06, not yet ported).
fn collections_frame(theme: &Theme, variant: SidebarVariant, built: Vec<AnyElement>) -> Div {
    let full = variant.shows_labels();
    let mut column = div().flex().flex_col().gap(theme.spacing(4.0));
    if full {
        column = column
            .w(theme.scaled(SidebarVariant::Full.width() - 32.0))
            .child(section_heading(theme, "Collections"))
            .children(built)
            .child(
                styles::text(theme, TextRole::Subtle)
                    .apply(div())
                    .child("No collections yet"),
            );
    } else {
        column = column.children(built);
    }
    column
}

/// The header's focusables: back, then forward.
pub(super) fn header(shell: &Shell, theme: &Theme) -> Vec<Focusable> {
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
            shell.can_go_back(),
            true,
        ),
        button(
            FORWARD_ID,
            Icon::ArrowRight,
            NavigateForward::LABEL,
            shell.can_go_forward(),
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
