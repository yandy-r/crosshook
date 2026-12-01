//! The tooltip bubble: a small elevated surface placed next to its anchor.
//!
//! [`render_tooltip`] draws the bubble through [`Positioned`], so it flips and shifts to stay
//! inside the window. The bubble is informational only: it is never focusable and never takes the
//! pointer, so it cannot steal focus or trap the cursor. The trigger that asks for it is
//! [`crate::overlay::triggers::tooltip::Tooltip`].

use gpui::{
    div, AnimationExt as _, AnyElement, App, InteractiveElement as _, IntoElement,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _,
};

use crate::focus::geometry::Rect;
use crate::overlay::motion;
use crate::overlay::placement::{AnchorTarget, Placement};
use crate::overlay::positioned::Positioned;
use crate::theme::styles::{surface, text, SurfaceKind, TextRole};
use crate::theme::Theme;

/// The widest a tooltip bubble grows, in logical pixels.
pub const TOOLTIP_MAX_WIDTH: f32 = 320.0;

/// The id of the bubble element, for tests and screen-reader queries.
const BUBBLE_ID: &str = "overlay.tooltip";

/// The id of the enter animation of the bubble.
const ENTER_ID: &str = "overlay.tooltip.enter";

/// The tooltip bubble with `text`, placed next to `anchor`.
///
/// The text is shown as given: `Tooltip::new` sanitizes it. The element carries the tooltip
/// role and name, is neither focusable nor tracked, and fades in when motion is allowed. Draw it
/// with `deferred(..)` from the root view.
pub(crate) fn render_tooltip(
    anchor: Rect,
    text_value: &str,
    placement: Placement,
    cx: &mut App,
) -> AnyElement {
    let (bubble, caption, max_width, animation) = {
        let theme = Theme::global(cx);
        (
            surface(theme, SurfaceKind::Elevated),
            text(theme, TextRole::Caption),
            theme.scaled(TOOLTIP_MAX_WIDTH),
            motion::enter(theme, cx),
        )
    };

    let bubble = caption
        .apply(bubble.apply(div()))
        .id(BUBBLE_ID)
        .role(gpui::Role::Tooltip)
        .aria_label(text_value.to_owned())
        .max_w(max_width)
        .child(text_value.to_owned());

    let bubble = match animation {
        Some(animation) => bubble
            .with_animation(ENTER_ID, animation, gpui::Styled::opacity)
            .into_any_element(),
        None => bubble.into_any_element(),
    };

    Positioned::new(AnchorTarget::Rect(anchor), placement, bubble).into_any_element()
}
