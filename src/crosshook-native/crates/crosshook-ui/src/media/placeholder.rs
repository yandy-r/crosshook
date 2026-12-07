//! Loading and blank surfaces for native cover art.

use crosshook_widgets::motion::motion_allowed;
use crosshook_widgets::skeleton::Skeleton;
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{canvas, div, AnyElement, App, Div, ElementId, IntoElement as _, Styled as _};

/// The existing static surface for empty art slots and Library first-load tiles.
pub fn blank_cover(theme: &Theme) -> Div {
    div()
        .size_full()
        .bg(theme.color(ColorToken::SkeletonColorTo))
}

/// A loading cover that fills its parent and animates only within the current clip.
/// The caller replaces it with the image or fallback when loading finishes.
pub fn cover_placeholder(id: impl Into<ElementId>, theme: &Theme, cx: &App) -> AnyElement {
    let skeleton = Skeleton::block(id);
    if !motion_allowed(theme, cx) {
        return skeleton.build(theme, cx);
    }

    // GPUI can lay out a virtual row for measurement or draw a scrolled-out portrait.
    // Build the animation in prepaint, when the scroll container's clip is known.
    let theme = theme.clone();
    canvas(
        move |bounds, window, cx| {
            let in_view = !bounds.intersect(&window.content_mask().bounds).is_empty();
            let mut surface = skeleton.visible(in_view).build(&theme, cx);
            surface.prepaint_as_root(bounds.origin, bounds.size.into(), window, cx);
            surface
        },
        |_, mut surface, window, cx| surface.paint(window, cx),
    )
    .size_full()
    .into_any_element()
}
