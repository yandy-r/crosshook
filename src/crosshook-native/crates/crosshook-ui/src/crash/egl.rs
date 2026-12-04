//! GPUI's GL startup can panic when NVIDIA EGL returns no display and no
//! error. Recognize only that panic during the initial Wayland window open.

use std::cell::Cell;
use std::panic::{self, AssertUnwindSafe, PanicHookInfo};
use std::path::Path;

use crate::platform::renderer::Renderer;

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Idle,
    Opening,
    Failed,
}

thread_local! {
    static STARTUP: Cell<State> = const { Cell::new(State::Idle) };
}

pub(crate) const FAILURE: &str =
    "Wayland EGL could not initialize a display (no EGL error reported)";

pub(crate) fn open<T>(
    renderer: Renderer,
    nvidia_present: bool,
    compositor: &str,
    open_window: impl FnOnce() -> T,
) -> T {
    if renderer == Renderer::Gl && nvidia_present && compositor == "Wayland" {
        STARTUP.set(State::Opening);
    }
    let result = open_window();
    STARTUP.set(State::Idle);
    result
}

/// Flag the known panic before the unwind. Other panics keep the crash report.
pub(super) fn mark_panic(info: &PanicHookInfo<'_>) -> bool {
    info.location()
        .is_some_and(|location| mark_panic_at(location.file(), location.line()))
}

fn mark_panic_at(file: &str, line: u32) -> bool {
    // khronos-egl 6.0.0, get_platform_display:
    // `eglGetPlatformDisplay` returned EGL_NO_DISPLAY but `eglGetError` returned EGL_SUCCESS.
    if STARTUP.get() == State::Opening
        && Path::new(file).ends_with("khronos-egl-6.0.0/src/lib.rs")
        && line == 1779
    {
        STARTUP.set(State::Failed);
        return true;
    }
    false
}

/// Unwind out of GPUI entirely. Its window and dispatch state may be partial.
pub(crate) fn run(event_loop: impl FnOnce()) -> Result<(), &'static str> {
    let result = panic::catch_unwind(AssertUnwindSafe(event_loop));
    let state = STARTUP.replace(State::Idle);
    match result {
        Ok(()) => Ok(()),
        Err(_) if state == State::Failed => Err(FAILURE),
        Err(payload) => panic::resume_unwind(payload),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EGL_CRATE: &str = "registry/khronos-egl-6.0.0/src/lib.rs";

    #[test]
    fn known_panic_site_matches_the_locked_egl_version() {
        let lock = include_str!("../../../../Cargo.lock");
        let mut egl_packages = lock
            .split("\n[[package]]\n")
            .filter(|package| package.starts_with("name = \"khronos-egl\"\n"));
        assert!(
            egl_packages.next().is_some_and(
                |package| package.starts_with("name = \"khronos-egl\"\nversion = \"6.0.0\"\n")
            ) && egl_packages.next().is_none(),
            "review the EGL panic site after a khronos-egl dependency change"
        );
    }

    #[test]
    fn only_the_known_panic_at_nvidia_wayland_gl_startup_requests_a_retry() {
        for (renderer, nvidia, compositor) in [
            (Renderer::Vulkan, true, "Wayland"),
            (Renderer::Gl, false, "Wayland"),
            (Renderer::Gl, true, "X11"),
        ] {
            open(renderer, nvidia, compositor, || {
                assert!(!mark_panic_at(EGL_CRATE, 1779));
            });
        }
        let result = run(|| {
            open(Renderer::Gl, true, "Wayland", || {
                assert!(!mark_panic_at("app.rs", 1779));
                assert!(!mark_panic_at(EGL_CRATE, 1778));
                assert!(mark_panic_at(EGL_CRATE, 1779));
                panic::resume_unwind(Box::new("simulate the recorded EGL panic"));
            });
        });
        assert_eq!(result, Err(FAILURE));
        assert!(!mark_panic_at(EGL_CRATE, 1779));
    }

    #[test]
    fn unrelated_window_panics_keep_unwinding() {
        let result = panic::catch_unwind(|| {
            run(|| {
                open(Renderer::Gl, true, "Wayland", || {
                    panic::resume_unwind(Box::new("unrelated panic"));
                });
            })
        });
        assert_eq!(
            result.unwrap_err().downcast_ref::<&str>(),
            Some(&"unrelated panic")
        );
        assert!(!mark_panic_at(EGL_CRATE, 1779));
    }
}
