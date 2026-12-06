//! Overlays bound to an owner element (YAN-3027): an open select's list box closes in the frame
//! its select stops being drawn (a route change, a collapsed section, a dropped `SelectState`).
//!
//! The owner marks itself drawn while it builds ([`Overlays::owner_drawn`]); the overlay layer's
//! probe reads and clears the mark during prepaint ([`Overlays::owner_probe`]). gpui builds every
//! element of a frame (also the views and overlay content laid out below the root) before it
//! prepaints any, so a mark missing at prepaint means the owner was not built this frame. The
//! check runs only when a frame draws: no timer, no polling. An owner inside a cached view
//! (`AnyView::cached`) is not rebuilt in frames that reuse the view, so it must not own one.

use gpui::{canvas, AnyElement, App, IntoElement as _, Styled as _, Window};

use super::OverlayHost;
use crate::overlay::model::OverlayId;
use crate::overlay::Overlays;

impl OverlayHost {
    /// Whether `id` has an owner that was not drawn since the last check; clears the mark.
    fn take_orphaned(&mut self, id: OverlayId) -> bool {
        self.owners
            .get_mut(&id)
            .is_some_and(|drawn| !std::mem::replace(drawn, false))
    }
}

impl Overlays {
    /// Binds the open overlay `id` to an owner element, which must call
    /// [`Overlays::owner_drawn`] every frame it builds; the overlay closes in the first frame
    /// that does not build it. The owner counts as drawn in the frame `id` opened in.
    pub(crate) fn bind_owner(&self, id: OverlayId, cx: &mut App) {
        self.0.update(cx, |host, _| {
            if host.stack.contains(id) {
                host.owners.insert(id, true);
            }
        });
    }

    /// Marks the owner of `id` drawn for this frame. Call it while building the owner.
    pub(crate) fn owner_drawn(&self, id: OverlayId, cx: &mut App) {
        self.0.update(cx, |host, _| {
            if let Some(drawn) = host.owners.get_mut(&id) {
                *drawn = true;
            }
        });
    }

    /// An invisible element whose prepaint closes `id`, after this frame, when it has an owner
    /// that was not drawn this frame. Focus then returns as for any close.
    pub(in crate::overlay) fn owner_probe(&self, id: OverlayId) -> AnyElement {
        let overlays = self.clone();
        canvas(
            move |_, window: &mut Window, cx: &mut App| {
                if overlays.0.update(cx, |host, _| host.take_orphaned(id)) {
                    // After this frame: the focus layer restores focus against the frame's
                    // registered controls.
                    window.defer(cx, move |_, cx| overlays.close(id, cx));
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_0()
        .into_any_element()
    }
}
