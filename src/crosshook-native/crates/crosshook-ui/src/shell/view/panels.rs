//! The page body (banner and the unported-route placeholder), the inspector, the context rail
//! and the console (drawer or status bar), plus the two resize handles.

use crosshook_widgets::focus::{A11y, Focusable, Role, Zone};
use crosshook_widgets::icons::Icon;
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, IconSize, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    accesskit, div, px, AnyElement, Div, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _,
};

use super::{DragKind, Shell, OPEN_CLASSIC_ID};
use crate::shell::route::Route;

/// Focus ids of the resize handles.
pub const INSPECTOR_HANDLE_ID: &str = "inspector.resize";
pub const DRAWER_HANDLE_ID: &str = "console.resize";
/// Focus id of the unguarded-instance warning's dismiss button (YAN-1939).
pub const INSTANCE_WARNING_DISMISS_ID: &str = "instance.warning.dismiss";
/// The unguarded-instance warning text (Classic's `InstanceGuardBanner`).
pub const INSTANCE_WARNING_TEXT: &str = "CrossHook could not confirm it is the only running copy (the instance lock or the session bus was unavailable). Avoid opening a second CrossHook window.";
/// One keyboard step of a resize handle, in logical pixels.
pub const RESIZE_STEP: i64 = 16;

/// The page's focusables on an unported route: the Classic button. A ported page builds its
/// own controls ([`crate::screens`]).
pub(super) fn page(shell: &Shell, theme: &Theme) -> Vec<Focusable> {
    if shell.library_page().is_some()
        || shell.community_page().is_some()
        || shell.proton_manager_page().is_some()
        || shell.settings_page().is_some()
        || shell.install_page().is_some()
        || shell.host_tools_page().is_some()
        || shell.compatibility_page().is_some()
    {
        return Vec::new();
    }
    let me = shell.me.clone();
    let label = if shell.handoff_pending {
        "Opening Classic UI…"
    } else {
        "Open in Classic UI"
    };
    let button = styles::button(theme, ButtonVariant::Primary, ButtonSize::Regular)
        .apply(div().id("button-face"), true)
        .flex()
        .items_center()
        .gap(theme.spacing(8.0))
        .child(styles::icon(
            theme,
            Icon::ExternalLink,
            IconSize::Md,
            ColorToken::Text,
        ))
        .child(label);
    vec![Focusable::new(
        OPEN_CLASSIC_ID,
        Zone::Content,
        A11y::new(Role::Button, "Open in Classic UI"),
        button,
    )
    // Stays enabled while pending so focus does not jump away; `open_classic` ignores repeats.
    .on_activate(move |_, cx| {
        me.update(cx, |shell, cx| shell.open_classic(None, cx)).ok();
    })]
}

/// The unguarded-instance warning's focusables: its dismiss button, or
/// nothing while the warning is hidden. Built like [`page`]'s controls so
/// the button joins the shell's Tab order.
pub(super) fn instance_warning(shell: &Shell, theme: &Theme) -> Vec<Focusable> {
    if !shell.instance_warning_visible() {
        return Vec::new();
    }
    let me = shell.me.clone();
    let button = styles::button(theme, ButtonVariant::Ghost, ButtonSize::Compact)
        .apply(div().id("button-face"), true)
        .flex()
        .items_center()
        .child("Dismiss");
    vec![Focusable::new(
        INSTANCE_WARNING_DISMISS_ID,
        Zone::Content,
        A11y::new(Role::Button, "Dismiss single-instance warning"),
        button,
    )
    .on_activate(move |_, cx| {
        me.update(cx, Shell::dismiss_instance_warning).ok();
    })]
}

/// The unguarded-instance warning strip: icon, text and the built dismiss
/// button. `built` comes from [`instance_warning`] through the shell's
/// focus build, so it is empty exactly when the strip must not render.
pub(super) fn instance_warning_strip(theme: &Theme, built: Vec<AnyElement>) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(theme.spacing(8.0))
        .child(
            styles::icon(
                theme,
                Icon::TriangleAlert,
                IconSize::Sm,
                ColorToken::Warning,
            )
            .flex_none(),
        )
        .child(
            styles::text(theme, TextRole::Body)
                .apply(div())
                .flex_1()
                .min_w_0()
                .child(INSTANCE_WARNING_TEXT),
        )
        .child(div().flex_none().children(built))
        .into_any_element()
}

/// A ported page's body: the banner (unless `banner` is false, e.g. Hero Detail, whose header
/// replaces it), the unguarded-instance warning, the page's notices (`notices`, e.g. the
/// Library's nag banners, YAN-904), then one card holding the page, which fills the rest of the
/// height (the page scrolls inside it, e.g. the Library's virtual grid). An empty `notices`
/// adds no element, so the card's place does not shift.
pub(super) fn ported_frame(
    theme: &Theme,
    route: Route,
    banner: bool,
    warning: Option<AnyElement>,
    notices: Vec<AnyElement>,
    content: AnyElement,
) -> AnyElement {
    let card = styles::surface(theme, styles::SurfaceKind::Card)
        .apply(div())
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .child(content);
    // The banners keep their height; the card gives up the room.
    let notices = (!notices.is_empty()).then(|| {
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(theme.spacing(12.0))
            .children(notices)
    });
    div()
        .size_full()
        .flex()
        .flex_col()
        .gap(theme.spacing(24.0))
        .p(theme.length(crosshook_widgets::theme::LengthToken::PagePadding))
        .children(banner.then(|| self::banner(theme, route).flex_none()))
        .children(warning)
        .children(notices)
        .child(card)
        .into_any_element()
}

/// The page body: the route's banner, then the placeholder card with the built button. It
/// scrolls when a short window or an enlarged console leaves too little height.
pub(super) fn page_frame(
    theme: &Theme,
    shell: &Shell,
    warning: Option<AnyElement>,
    built: Vec<AnyElement>,
) -> impl IntoElement {
    let route = shell.route();
    let mut card = styles::surface(theme, styles::SurfaceKind::Card)
        .apply(div())
        .flex()
        .flex_col()
        .gap(theme.spacing(12.0))
        .child(
            styles::text(theme, TextRole::Heading)
                .apply(div())
                .child("This page is not in the native preview yet"),
        )
        .child(
            styles::text(theme, TextRole::Muted)
                .apply(div())
                .child("Open it in the Classic UI. CrossHook restarts there and keeps your data."),
        )
        .child(div().flex().children(built));
    if let Some(error) = &shell.handoff_error {
        card = card.child(handoff_error(theme, error.clone()));
    }
    div()
        .id("page.scroll")
        .size_full()
        .overflow_y_scroll()
        .track_scroll(&shell.page_scroll)
        .flex()
        .flex_col()
        .gap(theme.spacing(24.0))
        .p(theme.length(crosshook_widgets::theme::LengthToken::PagePadding))
        .child(banner(theme, route).flex_none())
        .children(warning)
        .child(card.flex_none())
}

pub(super) fn handoff_error(theme: &Theme, message: gpui::SharedString) -> Div {
    div()
        .flex()
        .items_center()
        .gap(theme.spacing(8.0))
        .child(styles::icon(
            theme,
            Icon::TriangleAlert,
            IconSize::Sm,
            ColorToken::Warning,
        ))
        .child(
            styles::text(theme, TextRole::Body)
                .apply(div())
                .child(message),
        )
}

/// Element id of the banner title, the page's level-1 heading.
pub const PAGE_HEADING_ID: &str = "page.heading";

/// The page banner: eyebrow, title (the page heading) and summary, with the route's
/// decorative illustration.
///
/// Only the title is in the accessibility tree, as the page's level-1 heading; the eyebrow,
/// the summary and the illustration are decorative (no element id, so no AccessKit node).
pub fn banner(theme: &Theme, route: Route) -> Div {
    let info = route.info();
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(theme.spacing(24.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(theme.spacing(6.0))
                .min_w(px(0.0))
                .child(
                    styles::text(theme, TextRole::Eyebrow)
                        .apply(div())
                        .child(info.eyebrow),
                )
                .child(
                    styles::text(theme, TextRole::Title)
                        .apply(div())
                        .id(PAGE_HEADING_ID)
                        .role(accesskit::Role::Heading)
                        .aria_level(1)
                        .aria_label(info.banner_title)
                        .child(info.banner_title),
                )
                .child(
                    styles::text(theme, TextRole::Muted)
                        .apply(div())
                        .child(info.summary),
                ),
        )
        .child(styles::icon(
            theme,
            info.art,
            IconSize::Banner,
            ColorToken::Accent,
        ))
}

/// A resize handle as a stepper: Left/Right change the size by [`RESIZE_STEP`], and a mouse
/// press starts a drag. `size` is the strip's size in window pixels.
fn handle(shell: &Shell, kind: DragKind, size: (f32, f32)) -> Focusable {
    let (id, label) = match kind {
        DragKind::Inspector => (INSPECTOR_HANDLE_ID, "Inspector width"),
        DragKind::Drawer => (DRAWER_HANDLE_ID, "Console height"),
    };
    let zone = match kind {
        DragKind::Inspector => Zone::Inspector,
        DragKind::Drawer => Zone::Content,
    };
    let press = shell.me.clone();
    let step = shell.me.clone();
    let strip =
        div()
            .w(px(size.0))
            .h(px(size.1))
            .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                let position = match kind {
                    DragKind::Inspector => f32::from(event.position.x),
                    DragKind::Drawer => f32::from(event.position.y),
                };
                press
                    .update(cx, |shell, _| shell.begin_drag(kind, position))
                    .ok();
            });
    Focusable::new(id, zone, A11y::new(Role::Slider, label), strip).on_step(
        move |direction, _, cx| {
            step.update(cx, |shell, cx| {
                // Left widens the inspector (its edge moves left); Right raises the drawer.
                let delta = RESIZE_STEP * i64::from(direction);
                match kind {
                    DragKind::Inspector => {
                        let width = i64::from(shell.drawn_size(kind)) - delta;
                        shell.set_inspector_width(width, true, cx);
                    }
                    DragKind::Drawer => {
                        let height = i64::from(shell.drawn_size(kind)) + delta;
                        shell.set_drawer_height(height, true, cx);
                    }
                }
            })
            .ok();
        },
    )
}

pub(super) fn inspector_handle(shell: &Shell, strip: (f32, f32)) -> Focusable {
    handle(shell, DragKind::Inspector, strip)
}

pub(super) fn drawer_handle(shell: &Shell, strip: (f32, f32)) -> Focusable {
    handle(shell, DragKind::Drawer, strip)
}

fn rail_panel(theme: &Theme, title: &'static str, body: &'static str) -> Div {
    div()
        .size_full()
        .flex()
        .flex_col()
        .gap(theme.spacing(8.0))
        .p(theme.spacing(16.0))
        .bg(theme.color(ColorToken::Surface))
        .border_l_1()
        .border_color(theme.color(ColorToken::Border))
        .child(
            styles::text(theme, TextRole::Eyebrow)
                .apply(div())
                .child(title),
        )
        .child(
            styles::text(theme, TextRole::Muted)
                .apply(div())
                .child(body),
        )
}

/// The inspector rail. Its content comes with the Library port (M2-01).
pub(super) fn inspector(theme: &Theme) -> Div {
    rail_panel(theme, "Details", "Select a game to see its details here.")
}

/// The ultrawide context rail on the Library.
pub(super) fn context_rail(theme: &Theme) -> Div {
    rail_panel(theme, "Activity", "Recent launches appear here.")
}
