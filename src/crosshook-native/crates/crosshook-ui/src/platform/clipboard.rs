//! The clipboard seam (M1-22): views copy and paste text through
//! [`Clipboard`], so tests can swap in [`MemoryClipboard`].
//!
//! [`SystemClipboard`] is gpui's own clipboard (Wayland data device or X11
//! selection), which works inside the Flatpak sandbox with no portal and no
//! extra crate. Clipboard contents are runtime-only and never logged.

use std::cell::RefCell;

use gpui::{App, ClipboardItem};

/// Plain-text clipboard access.
pub trait Clipboard {
    /// Replaces the clipboard with `text`.
    fn write_text(&self, text: &str, cx: &mut App);
    /// The clipboard's text, or `None` when it is empty or holds no text.
    fn read_text(&self, cx: &App) -> Option<String>;
}

/// The desktop clipboard, through gpui.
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
    fn the_system_clipboard_writes_through_gpui(cx: &mut TestAppContext) {
        cx.update(|cx| {
            SystemClipboard.write_text("steam_appid 1245620", cx);
            assert_eq!(
                SystemClipboard.read_text(cx).as_deref(),
                Some("steam_appid 1245620")
            );
        });
    }
}
