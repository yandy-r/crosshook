//! [`SideScroll`]: the sideways scroll box shared by a horizontal [`TabStrip`] given a
//! [`TabScroll`] and a [`VirtualTable`] given a [`VirtualTable::min_width`].
//!
//! Horizontal scrolling (shift+wheel, which gpui turns into a horizontal delta on X11 and
//! Wayland, or a touchpad) scrolls the box; a plain vertical wheel is left to whatever scrolls
//! around it, as a browser does. A horizontal scroll over the box never reaches the page around
//! it (gpui turns a horizontal delta into a vertical one for a vertical-only container), not
//! even at either end of the box.
//!
//! [`TabStrip`]: crate::form::TabStrip
//! [`TabScroll`]: crate::form::TabScroll
//! [`VirtualTable`]: crate::virtual::VirtualTable
//! [`VirtualTable::min_width`]: crate::virtual::VirtualTable::min_width

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    Div, InteractiveElement as _, Pixels, Point, ScrollHandle, Stateful,
    StatefulInteractiveElement as _,
};

/// One sideways scroll box: its handle and the offset it last saw. Cloning shares it; the
/// widget that owns the box keeps one across frames.
#[derive(Clone, Default)]
pub(crate) struct SideScroll {
    handle: ScrollHandle,
    /// The box's offset as last seen by a build or a wheel event; `None` while a reveal is
    /// pending, whose result is not known yet.
    seen_x: Rc<Cell<Option<Pixels>>>,
}

impl SideScroll {
    /// The box's scroll handle (its offset and extent).
    pub(crate) fn handle(&self) -> &ScrollHandle {
        &self.handle
    }

    /// Records the current offset: nothing is pending.
    pub(crate) fn settle(&self) {
        self.seen_x.set(Some(self.handle.offset().x));
    }

    /// Marks a reveal whose offset gpui works out at layout.
    pub(crate) fn pend(&self) {
        self.seen_x.set(None);
    }

    /// Makes `el` the scroll box: horizontal overflow scrolls, gestures stay on their axis, and
    /// a horizontal scroll the box takes stops there.
    pub(crate) fn install(&self, el: Stateful<Div>) -> Stateful<Div> {
        let scroll = self.clone();
        el.overflow_x_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.handle)
            // Runs after the box's own scroll listener (bubble order is reverse registration),
            // so the box has already moved.
            .on_scroll(move |event, window, cx| {
                if scroll.took_scroll(event.delta.pixel_delta(window.line_height())) {
                    cx.stop_propagation();
                }
            })
    }

    /// Whether a wheel event over a box that can scroll is the box's: it moved the box, or it
    /// is a sideways scroll. A sideways scroll at either end moves nothing but is still kept
    /// from the page, which would turn it into a vertical scroll. The delta gpui applied went
    /// through its axis lock, so this also compares offsets.
    fn took_scroll(&self, delta: Point<Pixels>) -> bool {
        let now = self.handle.offset().x;
        let previous = self.seen_x.replace(Some(now));
        if delta.x == Pixels::ZERO || self.handle.max_offset().x <= Pixels::ZERO {
            return false;
        }
        previous.is_some_and(|previous| previous != now) || delta.x.abs() > delta.y.abs()
    }
}
