//! Asking the layer to focus a control that may not be drawn yet: [`FocusLayer::request_focus_and_reveal`].

use gpui::{App, Window};

use super::{FocusId, FocusLayer};

/// Frames a request waits for its control to be drawn: the frame that asks, the one that draws
/// the control's page, and a spare.
const ATTEMPTS: u8 = 4;

/// A control to focus, and the frames left to try.
pub(super) struct Request {
    id: FocusId,
    attempts: u8,
}

impl FocusLayer {
    /// Asks to focus `id` and reveal it in its scroll container once it is drawn: for an action
    /// that targets a control a host is about to show (a wizard moving to the stage that holds a
    /// field). The layer tries at the start of each of the next few frames, against the frame
    /// before, where [`FocusLayer::focus_and_reveal`] cannot (the registry is empty while the
    /// frame that asks is still being built), and gives up after a few. A later request replaces
    /// an earlier one.
    pub fn request_focus_and_reveal(&mut self, id: FocusId) {
        self.requested = Some(Request {
            id,
            attempts: ATTEMPTS,
        });
    }

    /// Runs the waiting request, at the start of a frame, before the registry is cleared.
    pub(super) fn apply_requested_focus(&mut self, window: &mut Window, cx: &mut App) {
        let Some(Request { id, attempts }) = self.requested.take() else {
            return;
        };
        if self.focus_and_reveal(&id, window, cx) {
            return;
        }
        if attempts > 1 {
            self.requested = Some(Request {
                id,
                attempts: attempts - 1,
            });
            // Nothing else may ask for the frame that would draw the control.
            window.refresh();
        }
    }
}
