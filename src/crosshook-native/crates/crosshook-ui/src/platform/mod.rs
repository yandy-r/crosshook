//! Toolkit-facing platform glue that needs no `crosshook-app` service:
//! the `malloc` tuning, command-line parsing, the renderer override, the GPUI Kit start on the embedded fonts and its theme mapping,
//! the focus keys for GPUI Kit widgets, the `log` → `tracing` bridge for
//! gpui's own diagnostics, and the file-dialog, link and clipboard seams
//! (their portal side is in `bridge`).

pub mod allocator;
pub mod cli;
pub mod clipboard;
pub mod dialogs;
pub mod kit_focus;
pub mod kit_fonts;
pub mod kit_theme;
pub mod links;
pub mod logging;
pub mod renderer;
