//! A gpui element that places its child next to an anchor, inside the window.
//!
//! [`Positioned`] is the gpui half of [`super::placement`]: it measures the child, asks [`place`]
//! where the child goes and moves the child there during prepaint. As an [`Element`] it is an
//! `IntoElement` through gpui's blanket impl. It is laid out absolutely with no inset, so it never
//! shifts its siblings. Wrap it in `deferred(..)` to draw it
//! above the base layout; give the child no margin, since the offset is computed from its bounds.
//!
//! The child is measured at its natural size. Callers cap the child to [`room`] and let it scroll,
//! so it always fits; [`place`] still clamps a child that does not.

use std::panic::Location;

use gpui::{
    px, AnyElement, App, Bounds, Element, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Point, Position, Style, Window,
};

use super::placement::{place, AnchorTarget, Placement, Size, GAP, MARGIN};
use crate::focus::geometry::Rect;

/// Places `child` next to an anchor, flipping and shifting it to stay inside the window.
pub struct Positioned {
    anchor: AnchorTarget,
    placement: Placement,
    child: AnyElement,
}

/// The largest size a placed child may take in `window`: the viewport less the client inset and
/// [`MARGIN`] on every side.
pub(crate) fn room(window: &Window) -> gpui::Size<Pixels> {
    let viewport = window.viewport_size();
    // The same area `prepaint` places into: the viewport less the client inset and the margin.
    let edge = window.client_inset().unwrap_or_default() + px(MARGIN);
    gpui::Size {
        width: (viewport.width - edge * 2.0).max(px(0.0)),
        height: (viewport.height - edge * 2.0).max(px(0.0)),
    }
}

impl Positioned {
    /// Places `child` on the preferred `placement` side of `anchor`, with the default [`GAP`]
    /// and [`MARGIN`].
    pub fn new(anchor: AnchorTarget, placement: Placement, child: impl IntoElement) -> Self {
        Self {
            anchor,
            placement,
            child: child.into_any_element(),
        }
    }
}

impl Element for Positioned {
    type RequestLayoutState = LayoutId;
    type PrepaintState = ();

    fn id(&self) -> Option<gpui::ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let child_layout_id = self.child.request_layout(window, cx);
        let style = Style {
            position: Position::Absolute,
            ..Style::default()
        };
        let layout_id = window.request_layout(style, [child_layout_id], cx);
        (layout_id, child_layout_id)
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child_layout_id: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let child_bounds = window.layout_bounds(*child_layout_id);
        let viewport = window.viewport_size();
        let inset = window.client_inset().unwrap_or_default();
        let inset = f32::from(inset);
        let viewport = Rect::new(
            inset,
            inset,
            f32::from(viewport.width) - 2.0 * inset,
            f32::from(viewport.height) - 2.0 * inset,
        );

        let placed = place(
            self.anchor,
            Size::new(
                f32::from(child_bounds.size.width),
                f32::from(child_bounds.size.height),
            ),
            viewport,
            self.placement,
            GAP,
            MARGIN,
        );

        let target = Point::new(px(placed.rect.x), px(placed.rect.y));
        window.with_element_offset(target - child_bounds.origin, |window| {
            self.child.prepaint(window, cx);
        });
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _child_layout_id: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}
