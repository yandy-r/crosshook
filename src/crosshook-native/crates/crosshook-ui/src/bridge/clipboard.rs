//! The clipboard seam (M1-22): views copy and paste text through
//! [`Clipboard`], so tests can swap in [`MemoryClipboard`].
//!
//! [`SystemClipboard`] is gpui's own clipboard (Wayland data device or X11
//! selection), which works inside the Flatpak sandbox with no portal and no
//! extra crate. Clipboard contents are runtime-only and never logged.

use std::cell::RefCell;

use gpui::{App, ClipboardItem};

/// What the adapter can establish about a clipboard write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyOutcome {
    /// The backend confirmed the write.
    Confirmed,
    /// The backend could not confirm the write.
    Unconfirmed,
}

/// Plain-text clipboard access.
pub trait Clipboard {
    /// Requests that the clipboard be replaced with `text`.
    fn write_text(&self, text: &str, cx: &mut App);
    /// Requests a write and reports whether the adapter can confirm it.
    fn copy_text(&self, text: &str, cx: &mut App) -> CopyOutcome {
        self.write_text(text, cx);
        CopyOutcome::Unconfirmed
    }
    /// The clipboard's text, or `None` when it is empty or holds no text.
    fn read_text(&self, cx: &App) -> Option<String>;
}

/// The desktop clipboard, through GPUI.
///
/// Writes use the adapter's unconfirmed outcome. GPUI gives no acknowledgement, and its
/// Wayland read can echo locally cached text through a prior offer or block on a foreign offer.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClipboard;

impl Clipboard for SystemClipboard {
    fn write_text(&self, text: &str, cx: &mut App) {
        cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
    }

    fn read_text(&self, cx: &App) -> Option<String> {
        cx.read_from_clipboard().and_then(|item| item.text())
    }
}

/// An in-memory clipboard for tests.
#[derive(Debug, Default)]
pub struct MemoryClipboard(RefCell<Option<String>>);

impl Clipboard for MemoryClipboard {
    fn write_text(&self, text: &str, _: &mut App) {
        *self.0.borrow_mut() = Some(text.to_owned());
    }

    fn read_text(&self, _: &App) -> Option<String> {
        self.0.borrow().clone()
    }

    fn copy_text(&self, text: &str, cx: &mut App) -> CopyOutcome {
        self.write_text(text, cx);
        CopyOutcome::Confirmed
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;

    #[gpui::test]
    fn the_memory_clipboard_round_trips_text(cx: &mut TestAppContext) {
        let clipboard = MemoryClipboard::default();
        cx.update(|cx| {
            assert_eq!(clipboard.read_text(cx), None);
            clipboard.write_text("Proton 9.0", cx);
            assert_eq!(clipboard.read_text(cx).as_deref(), Some("Proton 9.0"));
        });
    }

    #[gpui::test]
    fn the_system_clipboard_requests_a_write_without_claiming_confirmation(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| {
            assert_eq!(
                SystemClipboard.copy_text("steam_appid 1245620", cx),
                CopyOutcome::Unconfirmed
            );
            assert_eq!(
                SystemClipboard.read_text(cx).as_deref(),
                Some("steam_appid 1245620")
            );
        });
    }
}
