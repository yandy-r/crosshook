//! Speaks a text field's accessible description when the field takes focus (YAN-2823), the
//! native counterpart of Classic's `aria-describedby` on a text input.
//!
//! A [`crate::form::TextInput`], [`crate::form::SecretInput`] or [`crate::form::KeyValueTable`]
//! cell is GPUI Kit's text input, and Kit builds that input's AccessKit node itself: Kit 0.11
//! sets its role, name, placeholder and value but has no setter for a description, and gpui
//! gives an element no way to amend another element's node. Until Kit takes one (upstream), a
//! field given a description speaks it politely through the window's [`super::Announcer`] each
//! time it takes focus, after the screen reader reads the field itself, as a browser reads
//! `aria-describedby`. This is the announcer [`super::install_expanded_announcer`] installs;
//! without it nothing is spoken. The live regions drop a repeat of the same message within their
//! de-duplication window ([`super::LiveConfig`]), so moving quickly between cells that share a
//! description speaks it once.

use gpui::{App, SharedString};

/// Speaks `description`, if any, for a field that just took focus.
pub(crate) fn announce_focused(description: Option<&SharedString>, cx: &mut App) {
    let Some(description) = description.filter(|text| !text.trim().is_empty()) else {
        return;
    };
    if let Some(announcer) = super::expanded::installed(cx) {
        announcer.polite(description, cx);
    }
}
