//! Helpers that make drawn elements observable by headless tests, shared by the
//! screens that assert their text, roles and names. They live in the widgets
//! crate (`crosshook_widgets::parts`), where the shared cards draw with them.

pub(crate) use crosshook_widgets::parts::{observed, text_line};
