//! The vendored `gpui_tokio` (zed@f126950, Apache-2.0; see `vendor/gpui_tokio/NOTICE.md`).

#[path = "../../vendor/gpui_tokio/src/gpui_tokio.rs"]
mod vendored;

pub(crate) use vendored::{init_from_handle, Tokio};
