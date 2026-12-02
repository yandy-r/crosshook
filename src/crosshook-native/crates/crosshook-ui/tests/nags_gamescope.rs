//! The nag port's live platform read follows `GAMESCOPE_WAYLAND_DISPLAY`
//! (YAN-904): the nested-gamescope banner must show only inside a gamescope
//! session. Runs in its own test binary because it sets a process-wide
//! variable, and holds one serial test so nothing else reads the variable
//! while it is set.

// Test driver: waiting on the fixture app's runtime from a test thread,
// never a UI thread.
#![cfg(feature = "test-support")]
#![allow(clippy::disallowed_methods)]

use std::time::{Duration, Instant};

use crosshook_ui::bridge::{AppNags, LocalFuture, NagsPort};
use crosshook_ui::testing::fixture_app;

/// The variable core reads to classify the session.
const GAMESCOPE: &str = "GAMESCOPE_WAYLAND_DISPLAY";

/// Sets `GAMESCOPE` and restores whatever it held before, even on a panic.
struct SessionVariable(Option<std::ffi::OsString>);

impl SessionVariable {
    fn inside_gamescope() -> Self {
        let previous = std::env::var_os(GAMESCOPE);
        std::env::set_var(GAMESCOPE, "gamescope-0");
        Self(previous)
    }

    fn outside_gamescope() -> Self {
        let previous = std::env::var_os(GAMESCOPE);
        std::env::remove_var(GAMESCOPE);
        Self(previous)
    }
}

impl Drop for SessionVariable {
    fn drop(&mut self) {
        if let Some(previous) = &self.0 {
            std::env::set_var(GAMESCOPE, previous);
        } else {
            std::env::remove_var(GAMESCOPE);
        }
    }
}

/// Polls a port future while the fixture app's runtime does the work.
fn block_on_local<T>(future: LocalFuture<T>) -> T {
    let mut future = future;
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let std::task::Poll::Ready(value) = std::future::Future::poll(future.as_mut(), &mut cx) {
            return value;
        }
        assert!(Instant::now() < deadline, "local future did not finish");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn the_live_platform_read_follows_the_gamescope_session_variable() {
    let fixture = fixture_app().expect("fixture app");
    let port = AppNags::for_fixture(&fixture);

    let inside = SessionVariable::inside_gamescope();
    let live = block_on_local(port.platform());
    assert!(live.gamescope, "inside a gamescope session");
    drop(inside);

    let outside = SessionVariable::outside_gamescope();
    let live = block_on_local(port.platform());
    assert!(!live.gamescope, "outside a gamescope session");
    drop(outside);
}
