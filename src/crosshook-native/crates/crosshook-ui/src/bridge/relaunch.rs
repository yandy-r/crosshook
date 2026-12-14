//! CPU fallback (ADR-0006 C3): when no window opens, end this attempt and
//! re-exec on the next CPU renderer; never keep running headless.
//!
//! Environment variables that select a Vulkan/EGL driver must be set before
//! any thread or driver exists, so the next attempt is a fresh process image
//! (`execve`, same PID). Before the exec the app is shut down (jobs cancelled
//! with the bounded wait) and the bus name released; the instance lock fd is
//! close-on-exec, and the new image waits for it through the existing
//! `CROSSHOOK_INSTANCE_HANDOFF` path.

use std::os::unix::process::CommandExt as _;
use std::process::Command;

use crosshook_app::instance_lock::HANDOFF_ENV;

use super::renderer_policy::{inherited_env_restore, SystemFiles};
use super::session::{shutdown_app, Session};
use super::Started;
use crate::platform::renderer::{
    loader, Renderer, RendererPlan, RequestSource, FALLBACK_ATTEMPT_ENV, FALLBACK_AUTO_ENV,
    FALLBACK_REASON_ENV,
};
use crosshook_widgets::text::one_line;

/// Exit status when no renderer could open a window.
const EXIT_NO_RENDERER: i32 = 3;
/// Longest failure reason passed to the next attempt.
const REASON_MAX: usize = 240;

/// The next renderer to try and why each earlier candidate was skipped.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct NextAttempt {
    pub renderer: Option<Renderer>,
    pub skipped: Vec<String>,
}

/// Walks the fallback chain after `failed`, skipping CPU renderers whose
/// Mesa driver is not installed.
pub(crate) fn next_attempt(
    failed: Renderer,
    xdg_data_dirs: Option<&str>,
    probe: &impl loader::FileProbe,
) -> NextAttempt {
    let mut skipped = Vec::new();
    let mut candidate = failed.next_fallback();
    while let Some(renderer) = candidate {
        match loader::loader_env(renderer, xdg_data_dirs, probe) {
            Ok(_) => break,
            Err(unavailable) => {
                skipped.push(format!("{renderer}: {}", unavailable.reason));
                candidate = renderer.next_fallback();
            }
        }
    }
    NextAttempt {
        renderer: candidate,
        skipped,
    }
}

/// The next attempt after `plan` failed. The chain only moves forward from
/// the renderer an attempt was launched for, so relaunches cannot cycle.
pub(crate) fn decide_next(
    plan: &RendererPlan,
    xdg_data_dirs: Option<&str>,
    probe: &impl loader::FileProbe,
) -> NextAttempt {
    // A fallback attempt whose CPU renderer was unavailable ran as `auto`;
    // continue after the renderer it was meant to use, never from `auto`.
    let failed = match plan.attempted {
        Some(attempted) if plan.source == RequestSource::Fallback => attempted,
        _ => plan.renderer,
    };
    next_attempt(failed, xdg_data_dirs, probe)
}

/// Called on gpui's foreground thread when `open_window` failed. Shuts the
/// app down on tokio, then either re-execs on the next renderer or exits with
/// status 3 (`EXIT_NO_RENDERER`). Returns immediately; the process ends from tokio.
pub fn after_window_failure(session: &Session, error: &str) {
    let plan = session.plan().clone();
    let (reason, next) = prepare_retry(&plan, error);
    let app = session.app().clone();
    let watched_reason = reason.clone();
    let attempt: tokio::task::JoinHandle<()> = session.handle().spawn(async move {
        shutdown_app(&app).await;
        drop(app);
        retry(&plan, next, &reason)
    });
    // `attempt` only ends by exec or exit; if it panics instead, still exit
    // rather than keep a window-less process alive.
    session.handle().spawn(async move {
        if let Err(error) = attempt.await {
            tracing::error!(%error, "the renderer fallback task failed");
            give_up(&watched_reason);
        }
    });
}

/// The EGL panic already unwound GPUI's event loop. Finish the app before
/// using the same CPU retry as a returned window error.
pub(crate) fn after_egl_startup_panic(started: Started, error: &str) -> ! {
    let plan = started.session().plan().clone();
    let (reason, next) = prepare_retry(&plan, error);
    if !started.finish() {
        tracing::warn!("CrossHook exited before every job finished");
    }
    retry(&plan, next, &reason)
}

fn prepare_retry(plan: &RendererPlan, error: &str) -> (String, Option<Renderer>) {
    let reason = one_line(&format!("{}: {error}", plan.renderer), REASON_MAX);
    tracing::error!(renderer = %plan.renderer, reason = %reason, "no window could be opened");
    let next = decide_next(
        plan,
        std::env::var("XDG_DATA_DIRS").ok().as_deref(),
        &SystemFiles,
    );
    for skipped in &next.skipped {
        tracing::warn!(%skipped, "skipping an unavailable fallback renderer");
    }
    (reason, next.renderer)
}

fn retry(plan: &RendererPlan, next: Option<Renderer>, reason: &str) -> ! {
    match next {
        Some(renderer) => exec_attempt(plan, renderer, reason),
        None => give_up(reason),
    }
}

fn exec_attempt(plan: &RendererPlan, renderer: Renderer, reason: &str) -> ! {
    tracing::warn!(next = %renderer, "relaunching on a CPU renderer");
    let error = match std::env::current_exe() {
        Ok(exe) => {
            relaunch_command(exe, std::env::args_os().skip(1), plan, renderer, reason).exec()
        }
        Err(error) => error,
    };
    tracing::error!(%error, "could not relaunch CrossHook on a CPU renderer");
    give_up(reason)
}

/// gpui started headless (no Wayland or X11 display): shut down on tokio and
/// exit with status 3 (`EXIT_NO_RENDERER`) instead of running without a window.
pub fn exit_without_display(session: &Session) {
    tracing::error!("no Wayland or X11 display is available; not starting headless");
    let app = session.app().clone();
    let shutdown = session.handle().spawn(async move {
        shutdown_app(&app).await;
    });
    session.handle().spawn(async move {
        let _ = shutdown.await;
        // No display is not a renderer crash.
        let _ = tokio::task::spawn_blocking(super::renderer_breaker::disarm).await;
        eprintln!("CrossHook needs a Wayland or X11 display (WAYLAND_DISPLAY or DISPLAY).");
        std::process::exit(EXIT_NO_RENDERER)
    });
}

/// The command that re-runs this binary on `renderer`: same arguments, the
/// fallback marker and reason, the instance handoff, and the user's own
/// value (or none) of every loader variable this process changed.
pub(crate) fn relaunch_command(
    exe: std::path::PathBuf,
    args: impl IntoIterator<Item = std::ffi::OsString>,
    plan: &RendererPlan,
    renderer: Renderer,
    reason: &str,
) -> Command {
    let mut command = Command::new(exe);
    command
        .args(args)
        .env(FALLBACK_ATTEMPT_ENV, renderer.as_str())
        .env(FALLBACK_REASON_ENV, reason)
        .env(
            FALLBACK_AUTO_ENV,
            if plan.reason.crash_breaker_applies() {
                "1"
            } else {
                "0"
            },
        )
        .env(HANDOFF_ENV, "1");
    inherited_env_restore(plan).apply_std(&mut command);
    command
}

fn give_up(reason: &str) -> ! {
    tracing::error!(%reason, "giving up: no renderer could open a window");
    eprintln!(
        "CrossHook could not open a window with any renderer. Check that a Wayland \
         or X11 display is available, install Mesa's lavapipe or llvmpipe drivers, \
         or set CROSSHOOK_RENDERER; the log has the details."
    );
    std::process::exit(EXIT_NO_RENDERER)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::path::{Path, PathBuf};

    struct Files(HashSet<PathBuf>);
    impl loader::FileProbe for Files {
        fn is_file(&self, path: &Path) -> bool {
            self.0.contains(path)
        }
    }

    #[test]
    fn missing_lavapipe_skips_straight_to_llvmpipe_gl() {
        let probe = Files(
            [PathBuf::from("/usr/share/glvnd/egl_vendor.d/50_mesa.json")]
                .into_iter()
                .collect(),
        );
        let next = next_attempt(Renderer::Auto, None, &probe);
        assert_eq!(next.renderer, Some(Renderer::LlvmpipeGl));
        assert_eq!(next.skipped.len(), 1);
        assert!(next.skipped[0].starts_with("lavapipe:"));
    }

    fn plan(renderer: Renderer, source: RequestSource) -> RendererPlan {
        RendererPlan {
            renderer,
            requested: renderer,
            request_source: source,
            source,
            reason: crate::platform::renderer::DecisionReason::Preferred,
            gpu: Default::default(),
            notice_shown: None,
            attempted: None,
            fallback_reason: None,
            applied: Vec::new(),
            originals: Vec::new(),
            kept_explicit: Vec::new(),
            warnings: Vec::new(),
        }
    }

    #[test]
    fn a_fallback_that_ran_as_auto_continues_after_its_attempted_renderer() {
        let mesa = Files(
            [PathBuf::from("/usr/share/glvnd/egl_vendor.d/50_mesa.json")]
                .into_iter()
                .collect(),
        );
        let mut lavapipe_ran_as_auto = plan(Renderer::Auto, RequestSource::Fallback);
        lavapipe_ran_as_auto.attempted = Some(Renderer::Lavapipe);
        let next = decide_next(&lavapipe_ran_as_auto, None, &mesa);
        assert_eq!(next.renderer, Some(Renderer::LlvmpipeGl));
        let mut last_ran_as_auto = plan(Renderer::Auto, RequestSource::Fallback);
        last_ran_as_auto.attempted = Some(Renderer::LlvmpipeGl);
        assert_eq!(decide_next(&last_ran_as_auto, None, &mesa).renderer, None);
        let first = decide_next(&plan(Renderer::Auto, RequestSource::Default), None, &mesa);
        assert_eq!(first.renderer, Some(Renderer::LlvmpipeGl));
    }

    #[test]
    fn relaunch_command_carries_markers_and_restores_the_user_loader_env() {
        use std::ffi::{OsStr, OsString};
        let mut applied = plan(Renderer::Gl, RequestSource::Flag);
        applied.reason = crate::platform::renderer::DecisionReason::Requested;
        applied.applied = vec![loader::VK_DRIVER_FILES, loader::VK_ICD_FILENAMES];
        applied.originals = vec![
            (loader::VK_DRIVER_FILES, None),
            (loader::VK_ICD_FILENAMES, Some(OsString::from("/user.json"))),
        ];
        let command = relaunch_command(
            PathBuf::from("/app/bin/crosshook-ui"),
            [OsString::from("--renderer"), OsString::from("gl")],
            &applied,
            Renderer::LlvmpipeGl,
            "gl: no surface",
        );
        let envs: Vec<(&OsStr, Option<&OsStr>)> = command.get_envs().collect();
        let value = |key: &str| {
            envs.iter()
                .find(|(k, _)| *k == OsStr::new(key))
                .map(|(_, v)| *v)
        };
        assert_eq!(
            value(FALLBACK_ATTEMPT_ENV),
            Some(Some(OsStr::new("llvmpipe-gl")))
        );
        assert_eq!(
            value(FALLBACK_REASON_ENV),
            Some(Some(OsStr::new("gl: no surface")))
        );
        assert_eq!(value(HANDOFF_ENV), Some(Some(OsStr::new("1"))));
        // A forced renderer's chain is not automatic: no crash-breaker state.
        assert_eq!(value(FALLBACK_AUTO_ENV), Some(Some(OsStr::new("0"))));
        assert_eq!(
            value(loader::VK_ICD_FILENAMES),
            Some(Some(OsStr::new("/user.json")))
        );
        assert_eq!(value(loader::VK_DRIVER_FILES), Some(None));
        assert_eq!(value(loader::LIBGL_ALWAYS_SOFTWARE), None);
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            [OsStr::new("--renderer"), OsStr::new("gl")]
        );
    }

    #[test]
    fn chain_ends_when_no_cpu_driver_is_installed() {
        let next = next_attempt(Renderer::Gl, None, &Files(HashSet::new()));
        assert_eq!(next.renderer, None);
        assert_eq!(next.skipped.len(), 2);
        let last = next_attempt(Renderer::LlvmpipeGl, None, &Files(HashSet::new()));
        assert_eq!(
            last,
            NextAttempt {
                renderer: None,
                skipped: Vec::new()
            }
        );
    }
}
