//! Toolkit-facing platform glue that needs no `crosshook-app` service:
//! command-line parsing, the renderer override, the GPUI Kit theme mapping,
//! the focus keys for GPUI Kit widgets, and the `log` → `tracing` bridge for
//! gpui's own diagnostics.

pub mod cli;
pub mod kit_focus;
pub mod kit_theme;
pub mod logging;
pub mod renderer;
