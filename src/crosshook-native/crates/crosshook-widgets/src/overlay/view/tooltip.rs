//! The tooltip view: a small elevated bubble placed next to its anchor.
//!
//! [`Tooltip`] is the description of one tooltip: the key of the target it explains, its sanitized
//! text and where it prefers to sit. [`render_tooltip`] draws the bubble through [`Positioned`], so
//! it flips and shifts to stay inside the window. The bubble is informational only: it is never
//! focusable and never takes the pointer, so it cannot steal focus or trap the cursor.

use std::borrow::Cow;

use gpui::{
    div, AnimationExt as _, AnyElement, App, ElementId, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
};

use crate::focus::focusable::bounds_probe;
use crate::focus::geometry::Rect;
use crate::focus::FocusId;
use crate::overlay::host::Overlays;
use crate::overlay::model::TooltipTrigger;
use crate::overlay::motion;
use crate::overlay::placement::{AnchorTarget, Placement};
use crate::overlay::positioned::Positioned;
use crate::text::one_line;
use crate::theme::styles::{surface, text, SurfaceKind, TextRole};
use crate::theme::Theme;

/// The widest a tooltip bubble grows, in logical pixels.
pub const TOOLTIP_MAX_WIDTH: f32 = 320.0;

/// The most characters a tooltip shows; longer text is cut with `…`.
pub const MAX_TOOLTIP_CHARS: usize = 200;

/// The id of the bubble element, for tests and screen-reader queries.
const BUBBLE_ID: &str = "overlay.tooltip";

/// The id prefix of the wrapper that anchors a tooltip.
const ANCHOR_ID: &str = "overlay-tooltip-anchor";

/// The id of the enter animation of the bubble.
const ENTER_ID: &str = "overlay.tooltip.enter";

/// A tooltip: the target it describes, its one-line text and its preferred placement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tooltip {
    key: FocusId,
    text: Cow<'static, str>,
    placement: Placement,
}

impl Tooltip {
    /// A tooltip for the target `key`. The text is flattened to one line and bounded to
    /// [`MAX_TOOLTIP_CHARS`] characters; the placement is [`Placement::ABOVE_CENTER`].
    pub fn new(key: impl Into<FocusId>, text: impl Into<Cow<'static, str>>) -> Self {
        let text = text.into();
        Self {
            key: key.into(),
            text: Cow::Owned(one_line(&text, MAX_TOOLTIP_CHARS)),
            placement: Placement::ABOVE_CENTER,
        }
    }

    /// Sets the preferred placement.
    pub fn placement(mut self, placement: Placement) -> Self {
        self.placement = placement;
        self
    }

    /// The target this tooltip describes.
    pub fn key(&self) -> &FocusId {
        &self.key
    }

    /// The sanitized text.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The preferred placement.
    pub fn placement_of(&self) -> Placement {
        self.placement
    }

    /// Wraps `child` so this tooltip shows for it.
    ///
    /// The wrapper registers where it was drawn with `overlays` on every frame, asks for the
    /// tooltip when the pointer enters and withdraws it (hiding it when shown) when the pointer
    /// leaves. It carries the text as its accessible description. The keyboard trigger and the
    /// hide on key press or click are handled by the root view's install. The tooltip is never
    /// shown while [`Overlays::tooltips_suppressed`] is true.
    pub fn wrap(self, overlays: &Overlays, child: impl IntoElement) -> AnyElement {
        let Self {
            key,
            text,
            placement,
        } = self;
        let id = ElementId::from((
            ElementId::from(ANCHOR_ID),
            SharedString::from(key.as_str().to_owned()),
        ));

        let probe = {
            let overlays = overlays.clone();
            let key = key.clone();
            let text = text.clone();
            bounds_probe(move |rect, _, cx| {
                overlays.register_tooltip(key, rect, &text, placement, cx);
            })
        };

        let overlays = overlays.clone();
        div()
            .id(id)
            .relative()
            .aria_description(SharedString::from(text.into_owned()))
            .on_hover(move |hovered, _, cx| {
                if *hovered {
                    let suppressed = overlays.tooltips_suppressed(cx);
                    overlays.request_tooltip(key.clone(), TooltipTrigger::Pointer, suppressed, cx);
                } else {
                    overlays.cancel_tooltip(&key, TooltipTrigger::Pointer, cx);
                }
            })
            .child(child)
            .child(probe)
            .into_any_element()
    }
}

/// The tooltip bubble with `text`, placed next to `anchor`.
///
/// The text is shown as given: [`Tooltip::new`] sanitizes it. The element carries the tooltip
/// role and name, is neither focusable nor tracked, and fades in when motion is allowed. Draw it
/// with `deferred(..)` from the root view.
pub(crate) fn render_tooltip(
    anchor: Rect,
    text_value: &str,
    placement: Placement,
    _window: &mut Window,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlay::placement::{Align, Side};

    #[test]
    fn the_text_is_flattened_to_one_line() {
        let tip = Tooltip::new("nav.library", " Open\nthe\u{202E} library\t ");
        assert_eq!(tip.text(), "Open the library");
    }

    #[test]
    fn the_text_is_bounded() {
        let tip = Tooltip::new("nav.library", "x".repeat(MAX_TOOLTIP_CHARS + 50));
        assert_eq!(tip.text().chars().count(), MAX_TOOLTIP_CHARS + 1);
        assert!(tip.text().ends_with('…'));
    }

    #[test]
    fn the_default_placement_is_above_and_centred() {
        let tip = Tooltip::new("nav.library", "Library");
        assert_eq!(tip.placement_of(), Placement::ABOVE_CENTER);
    }

    #[test]
    fn the_placement_can_be_replaced() {
        let below = Placement {
            side: Side::Bottom,
            align: Align::Start,
        };
        let tip = Tooltip::new("nav.library", "Library").placement(below);
        assert_eq!(tip.placement_of(), below);
    }

    #[test]
    fn the_accessors_return_what_was_given() {
        let tip = Tooltip::new("nav.library", "Library");
        assert_eq!(tip.key(), &FocusId::new("nav.library"));
        assert_eq!(tip.text(), "Library");
    }
}
