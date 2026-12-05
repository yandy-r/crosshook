//! The pre-READY window-presentation notice (YAN-2052).
//!
//! READY needs painted frames, and neither WebKitGTK nor the native UI draws while the window
//! is not presented (minimized, on another virtual desktop, a display that is off). The runner
//! cannot probe those cases, so the shell reports them: in bench mode, and only until READY,
//! [`report_presentation`] writes [`WINDOW_NOT_PRESENTED`] when the window stops being
//! presented and [`WINDOW_PRESENTED_AGAIN`] when it comes back after that. The runner turns a
//! READY timeout whose last notice said hidden into `WINDOW_HIDDEN`.
//!
//! Only changes are written, one line each, under a lock held across the write so concurrent
//! reports cannot reach stderr out of order. READY semantics do not change.

use std::io::Write;
use std::sync::Mutex;

use super::env::bench_enabled;
use super::ready::ready_fired;
use super::util::write_line_to;

/// Written when the window stops being presented before READY.
pub const WINDOW_NOT_PRESENTED: &str = "BENCH_WAITING: window not presented";
/// Written when the window is presented again after a [`WINDOW_NOT_PRESENTED`] line.
pub const WINDOW_PRESENTED_AGAIN: &str = "BENCH_WAITING: window presented again";

/// Whether the last line written was [`WINDOW_NOT_PRESENTED`].
static HIDDEN_REPORTED: Mutex<bool> = Mutex::new(false);

/// Report whether the app window is presented. A no-op unless `CROSSHOOK_BENCH=1`, after READY,
/// or when the state did not change since the last line.
///
/// # Errors
/// A failed stderr write.
pub fn report_presentation(presented: bool) -> Result<(), String> {
    if !bench_enabled() {
        return Ok(());
    }
    report_to(
        &HIDDEN_REPORTED,
        ready_fired,
        presented,
        &mut std::io::stderr().lock(),
    )
    .map_err(|e| format!("failed to write BENCH_WAITING notice: {e}"))
}

/// The change-only state machine behind [`report_presentation`], with the gate already passed.
fn report_to(
    hidden_reported: &Mutex<bool>,
    ready: impl FnOnce() -> bool,
    presented: bool,
    out: &mut impl Write,
) -> std::io::Result<()> {
    let mut hidden = hidden_reported
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if ready() || *hidden != presented {
        return Ok(());
    }
    let line = if presented {
        WINDOW_PRESENTED_AGAIN
    } else {
        WINDOW_NOT_PRESENTED
    };
    write_line_to(out, line)?;
    *hidden = !presented;
    Ok(())
}

#[cfg(test)]
mod tests;
