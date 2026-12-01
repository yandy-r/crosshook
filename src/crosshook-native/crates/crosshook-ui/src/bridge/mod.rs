//! The only module that calls `crosshook-app` or `crosshook-core`, and the
//! only place blocking I/O runs (AGENTS.md § Native UI rules).
//!
//! Core and app work runs on the tokio runtime built after Phase A, never on
//! gpui's foreground thread: [`runtime::assert_off_ui_thread`] enforces that
//! at runtime and the `core_calls_stay_in_bridge` test enforces the module
//! boundary.

mod crash;
#[cfg(feature = "test-support")]
pub(crate) mod fixture;
mod gpui_tokio;
pub mod handoff;
pub mod layout_prefs;
mod relaunch;
mod renderer_policy;
pub mod runtime;
mod session;
mod signals;
pub mod startup;
mod theme_prefs;

pub(crate) use crosshook_app::instance_lock::APP_ID;

pub use crash::{acknowledge_crash, export_diagnostics, install_crash_reporting};
pub use handoff::open_classic;
pub use layout_prefs::{layout_limits, LayoutWriter};
pub use relaunch::{after_window_failure, exit_without_display, EXIT_NO_RENDERER};
pub use session::Session;
pub use signals::quit_on_termination;
pub use startup::{
    activate_running_instance, start, StartError, StartOptions, Started, BOOTSTRAP_DONE_MARK,
    PLATFORM_DONE_MARK,
};

/// Trace mark recorded as gpui's event loop starts (ordering test).
pub const EVENT_LOOP_MARK: &str = "ui:event_loop:begin";

/// Records [`EVENT_LOOP_MARK`]; the first call inside `Application::run`.
pub fn mark_event_loop_begin() {
    crosshook_core::platform::trace::mark(EVENT_LOOP_MARK);
}

#[cfg(test)]
mod tests;
