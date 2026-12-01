//! The seam for screen-reader announcements of toasts and alerts.
//!
//! The window's [`crate::a11y::Announcer`] implements it; pass a clone to
//! [`super::Overlays::with_announcer`]. Without one, the host announces through
//! [`SilentAnnouncer`], which does nothing.

use gpui::App;

/// How urgently a message is announced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Politeness {
    /// Waits for the screen reader to finish speaking (a status toast).
    Polite,
    /// Interrupts the screen reader (an error or alert).
    Assertive,
}

/// Speaks a message to assistive technology.
pub trait Announcer {
    /// Announces `message`. The text must already be path-free.
    fn announce(&self, message: &str, politeness: Politeness, cx: &mut App);
}

/// An [`Announcer`] that says nothing.
#[derive(Debug, Clone, Copy, Default)]
pub struct SilentAnnouncer;

impl Announcer for SilentAnnouncer {
    fn announce(&self, _message: &str, _politeness: Politeness, _cx: &mut App) {}
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::{Announcer, Politeness, SilentAnnouncer};

    #[gpui::test]
    fn the_silent_announcer_accepts_every_politeness(cx: &mut TestAppContext) {
        cx.update(|cx| {
            SilentAnnouncer.announce("Saved", Politeness::Polite, cx);
            SilentAnnouncer.announce("Failed", Politeness::Assertive, cx);
        });
    }
}
