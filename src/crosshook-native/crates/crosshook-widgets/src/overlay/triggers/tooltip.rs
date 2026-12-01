//! The tooltip trigger: [`Tooltip`] wraps a control so its tooltip shows on hover.
//!
//! A [`Tooltip`] is the key of the target it explains, its sanitized text and where it prefers to
//! sit. [`Tooltip::wrap`] registers the wrapper's bounds with [`Overlays`] every frame and asks for
//! the tooltip on pointer enter; the host draws the bubble (`view::tooltip`).

use std::borrow::Cow;

use gpui::{
    div, AnyElement, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _,
};

use crate::focus::focusable::bounds_probe;
use crate::focus::{FocusId, FocusLayer, Focusable};
use crate::overlay::host::Overlays;
use crate::overlay::model::TooltipTrigger;
use crate::overlay::placement::Placement;
use crate::text::one_line;

/// The most characters a tooltip shows; longer text is cut with `…`.
pub const MAX_TOOLTIP_CHARS: usize = 200;

/// The id prefix of the wrapper that anchors a tooltip.
const ANCHOR_ID: &str = "overlay-tooltip-anchor";

/// A tooltip: the target it describes, its one-line text and its preferred placement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tooltip {
    key: FocusId,
    id: ElementId,
    text: SharedString,
    placement: Placement,
}

impl Tooltip {
    /// A tooltip for the target `key`. The text is flattened to one line and bounded to
    /// [`MAX_TOOLTIP_CHARS`] characters; the placement is [`Placement::ABOVE_CENTER`].
    pub fn new(key: impl Into<FocusId>, text: impl Into<Cow<'static, str>>) -> Self {
        let text = text.into();
        let key = key.into();
        let id = ElementId::from((ElementId::from(ANCHOR_ID), key.shared()));
        Self {
            key,
            id,
            text: one_line(&text, MAX_TOOLTIP_CHARS).into(),
            placement: Placement::ABOVE_CENTER,
        }
    }

    /// Sets the preferred placement.
    pub fn placement(mut self, placement: Placement) -> Self {
        self.placement = placement;
        self
    }

    /// Wraps `child` so this tooltip shows for it.
    ///
    /// The wrapper registers where it was drawn with `overlays` on every frame, asks for the
    /// tooltip when the pointer enters and withdraws it (hiding it when shown) when the pointer
    /// leaves. It carries the text as its accessible description. The keyboard trigger and the
    /// hide on key press or click are handled by the root view's install. The tooltip is never
    /// shown in controller mode or while a menu is open.
    pub fn wrap(&self, overlays: &Overlays, child: impl IntoElement) -> AnyElement {
        self.wrap_child(overlays, child, Some(self.text.clone()))
    }

    /// Wraps a focusable and gives its accessible node the tooltip text.
    pub fn wrap_focusable(
        &self,
        overlays: &Overlays,
        child: Focusable,
        focus: &mut FocusLayer,
        window: &gpui::Window,
        cx: &mut gpui::App,
    ) -> AnyElement {
        let child = child
            .description(self.text.clone())
            .build(focus, window, cx);
        self.wrap_child(overlays, child, None)
    }

    fn wrap_child(
        &self,
        overlays: &Overlays,
        child: impl IntoElement,
        description: Option<SharedString>,
    ) -> AnyElement {
        let Self {
            key,
            id,
            text,
            placement,
        } = self.clone();

        let probe = {
            let overlays = overlays.clone();
            let key = key.clone();
            bounds_probe(move |rect, window, cx| {
                overlays.register_tooltip(key, rect, text, placement, window, cx);
            })
        };

        let overlays = overlays.clone();
        let mut wrapper = div().id(id).relative();
        if let Some(description) = description {
            wrapper = wrapper.aria_description(description);
        }
        wrapper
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::focus::FocusId;
    use crate::overlay::placement::{Align, Side};

    #[test]
    fn the_text_is_flattened_to_one_line() {
        let tip = Tooltip::new("nav.library", " Open\nthe\u{202E} library\t ");
        assert_eq!(tip.text.as_ref(), "Open the library");
    }

    #[test]
    fn the_text_is_bounded() {
        let tip = Tooltip::new("nav.library", "x".repeat(MAX_TOOLTIP_CHARS + 50));
        assert_eq!(tip.text.as_ref().chars().count(), MAX_TOOLTIP_CHARS + 1);
        assert!(tip.text.as_ref().ends_with('…'));
    }

    #[test]
    fn the_default_placement_is_above_and_centred() {
        let tip = Tooltip::new("nav.library", "Library");
        assert_eq!(tip.placement, Placement::ABOVE_CENTER);
    }

    #[test]
    fn the_placement_can_be_replaced() {
        let below = Placement {
            side: Side::Bottom,
            align: Align::Start,
        };
        let tip = Tooltip::new("nav.library", "Library").placement(below);
        assert_eq!(tip.placement, below);
    }

    #[test]
    fn the_accessors_return_what_was_given() {
        let tip = Tooltip::new("nav.library", "Library");
        assert_eq!(&tip.key, &FocusId::new("nav.library"));
        assert_eq!(tip.text.as_ref(), "Library");
    }
}
