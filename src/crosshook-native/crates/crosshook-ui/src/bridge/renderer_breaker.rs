//! Renderer crash-loop breaker (M5-03).
//!
//! Phase A reads the markers before deciding; once Phase B succeeded, `start`
//! writes `renderer-starting` (holding the renderer it runs), before gpui
//! creates any surface, so a bootstrap failure is never taken for a renderer
//! crash. A healthy run removes it 10 s after its window
//! opened, and a clean exit removes it too, so a marker found at the next
//! start means the previous run ended early: likely a renderer crash such as
//! a delayed driver SIGSEGV. The `auto` decision then steps down one level
//! (`select_renderer`), and the level it stepped down to is kept in
//! `renderer-fallback` for the rest of the login session, so a crash that
//! only hits every other start cannot alternate with healthy ones.
//!
//! Both files live in the private runtime directory
//! (`crosshook_core::runtime_files::runtime_state_dir`) and vanish at logout.
//! A renderer the user forced is never second-guessed: its start neither
//! consults nor writes the files and clears both. Without a usable runtime
//! directory the breaker is off and startup continues with a warning.

use std::time::Duration;

use crosshook_core::runtime_files::{
    read_state_file, remove_state_file, runtime_state_dir, write_state_file, PrivateDir,
};

use super::session::Session;
use crate::platform::renderer::{CrashState, DecisionReason, Renderer, RendererPlan};

/// Written before the compositor exists; removed once the run is healthy.
const STARTING_MARKER: &str = "renderer-starting";
/// The renderer an earlier start in this login session fell back to.
const SESSION_FLOOR: &str = "renderer-fallback";
/// The renderer toast already shown in this login session.
const NOTICE_SHOWN: &str = "renderer-notice";
/// Longest notice key read.
const NOTICE_MAX: u64 = 1024;
/// Longest marker read; a renderer name is a few bytes.
const MARKER_MAX: u64 = 64;

/// How long a window must stay up before the run counts as healthy.
const HEALTHY_AFTER: Duration = Duration::from_secs(10);

/// The breaker's runtime directory for one Phase A, or the reason it is off.
pub(super) struct Breaker {
    dir: Result<PrivateDir, String>,
}

impl Breaker {
    /// Opens the private runtime state directory.
    pub(super) fn open() -> Self {
        Self {
            dir: runtime_state_dir()
                .map_err(|error| format!("renderer crash breaker is off: {error}")),
        }
    }

    /// A breaker that reads and writes nothing (bench runs, whose harness
    /// kills the app at will).
    pub(super) fn disabled() -> Self {
        Self {
            dir: Err(String::new()),
        }
    }

    /// The markers a previous start left. Unreadable or invalid markers are
    /// ignored and reported in `warnings`.
    pub(super) fn read(&self, warnings: &mut Vec<String>) -> CrashState {
        let Ok(dir) = &self.dir else {
            return CrashState::default();
        };
        CrashState {
            // The marker's presence is the signal: one emptied by a kill
            // between truncate and write still means the run ended early.
            crashed: read_renderer(dir, STARTING_MARKER, warnings)
                .map(|r| r.unwrap_or(Renderer::Auto)),
            session_floor: read_renderer(dir, SESSION_FLOOR, warnings).flatten(),
        }
    }

    /// Records this start's decision: arms the marker for a renderer `auto`
    /// (or the no-window fallback) picked, and keeps a fallback level for the
    /// session; clears both for a renderer the user forced. Returns warnings.
    pub(super) fn record(&self, plan: &RendererPlan) -> Vec<String> {
        let dir = match &self.dir {
            Ok(dir) => dir,
            Err(reason) if reason.is_empty() => return Vec::new(),
            Err(reason) => return vec![reason.clone()],
        };
        let mut warnings = Vec::new();
        let mut check = |what: &str, result: Result<(), String>| {
            if let Err(error) = result {
                warnings.push(format!("renderer crash breaker could not {what}: {error}"));
            }
        };
        if plan.reason.crash_breaker_applies() {
            check(
                "arm its marker",
                write_renderer(dir, STARTING_MARKER, plan.renderer),
            );
            if matches!(
                plan.reason,
                DecisionReason::PreviousCrash { .. } | DecisionReason::NoWindow { auto: true }
            ) {
                check(
                    "keep the session fallback",
                    write_renderer(dir, SESSION_FLOOR, plan.renderer),
                );
            }
        } else {
            for name in [STARTING_MARKER, SESSION_FLOOR, NOTICE_SHOWN] {
                check(
                    "clear a marker",
                    remove_state_file(dir, name)
                        .map(drop)
                        .map_err(|e| e.to_string()),
                );
            }
        }
        warnings
    }

    /// The key of the renderer toast already shown in this login session.
    pub(super) fn notice_shown(&self) -> Option<String> {
        let dir = self.dir.as_ref().ok()?;
        read_state_file(dir, NOTICE_SHOWN, NOTICE_MAX)
            .ok()
            .flatten()
    }
}

/// Arms the breaker for `plan` once bootstrap succeeded: records the marker
/// (or clears the files for a forced renderer), and reads which toast this
/// login session already showed. Blocking file I/O, before the event loop.
pub(super) fn arm(plan: &mut RendererPlan) {
    let breaker = if super::bench::enabled() {
        Breaker::disabled()
    } else {
        Breaker::open()
    };
    let warnings = breaker.record(plan);
    plan.warnings.extend(warnings);
    plan.notice_shown = breaker.notice_shown();
}

/// Remembers that the renderer toast `key` was shown, so later starts in
/// this login session stay quiet about the same fallback. Off the UI thread.
pub fn remember_renderer_notice(session: &Session, key: String) {
    session.handle().spawn_blocking(move || {
        if let Ok(dir) = runtime_state_dir() {
            if let Err(error) = write_state_file(&dir, NOTICE_SHOWN, &key) {
                tracing::warn!(%error, "the renderer notice could not be remembered");
            }
        }
    });
}

/// Removes the starting marker: the run is healthy or exiting cleanly.
/// Blocking file I/O; call it off the UI thread.
pub(super) fn disarm() {
    let Ok(dir) = runtime_state_dir() else {
        return;
    };
    if let Err(error) = remove_state_file(&dir, STARTING_MARKER) {
        tracing::warn!(%error, "the renderer crash marker could not be removed");
    }
}

/// Schedules [`disarm`] [`HEALTHY_AFTER`] after the window opened, on the
/// app runtime (never the UI thread). A run that dies first leaves the marker.
pub fn arm_health_timer(session: &Session) {
    if !session.plan().reason.crash_breaker_applies() {
        return;
    }
    session.handle().spawn(async {
        tokio::time::sleep(HEALTHY_AFTER).await;
        if tokio::task::spawn_blocking(disarm).await.is_ok() {
            tracing::info!("renderer healthy; crash marker cleared");
        }
    });
}

/// Debug builds only: the simulated renderer crash of M5-03's manual test.
/// With `CROSSHOOK_TEST_RENDERER_CRASH=<renderer>` (`auto`, `gl`, …) a run on
/// that renderer aborts 3 s after its window opened, like a delayed driver
/// SIGSEGV; the next start must step down and stay down. Release builds
/// ignore the variable.
pub fn arm_crash_simulation(session: &Session) {
    #[cfg(debug_assertions)]
    {
        let renderer = session.plan().renderer;
        let wanted = std::env::var(CRASH_TEST_ENV).ok();
        if wanted.as_deref().and_then(Renderer::parse) == Some(renderer) {
            tracing::warn!(%renderer, "simulated renderer crash in 3 s ({CRASH_TEST_ENV})");
            session.handle().spawn(async {
                tokio::time::sleep(Duration::from_secs(3)).await;
                std::process::abort();
            });
        }
    }
    #[cfg(not(debug_assertions))]
    let _ = session;
}

/// See [`arm_crash_simulation`].
#[cfg(debug_assertions)]
const CRASH_TEST_ENV: &str = "CROSSHOOK_TEST_RENDERER_CRASH";

/// `None` when the file does not exist; `Some(None)` when it holds no valid
/// renderer.
fn read_renderer(
    dir: &PrivateDir,
    name: &str,
    warnings: &mut Vec<String>,
) -> Option<Option<Renderer>> {
    match read_state_file(dir, name, MARKER_MAX) {
        Ok(None) => None,
        Ok(Some(text)) => {
            let renderer = Renderer::parse(text.trim());
            if renderer.is_none() {
                warnings.push(format!("renderer marker {name} holds no valid renderer"));
            }
            Some(renderer)
        }
        Err(error) => {
            warnings.push(format!("renderer marker {name} could not be read: {error}"));
            None
        }
    }
}

fn write_renderer(dir: &PrivateDir, name: &str, renderer: Renderer) -> Result<(), String> {
    write_state_file(dir, name, &format!("{renderer}\n")).map_err(|e| e.to_string())
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)] // temporary directory fixtures, never a UI thread
mod tests {
    use std::os::unix::fs::PermissionsExt as _;

    use crosshook_core::runtime_files::{open_private_dir, CandidateRoot, LogDirCandidate};

    use super::*;
    use crate::platform::renderer::RequestSource;

    fn breaker() -> (tempfile::TempDir, Breaker) {
        let root = tempfile::tempdir().expect("temp dir");
        std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o700))
            .expect("chmod");
        let candidate = LogDirCandidate {
            root: root.path().to_path_buf(),
            relative: vec!["crosshook"],
            kind: CandidateRoot::Runtime,
        };
        let dir = open_private_dir(&candidate).expect("dir");
        (root, Breaker { dir: Ok(dir) })
    }

    fn plan(renderer: Renderer, reason: DecisionReason) -> RendererPlan {
        RendererPlan {
            renderer,
            requested: renderer,
            request_source: RequestSource::Default,
            source: RequestSource::Default,
            reason,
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

    fn state(breaker: &Breaker) -> CrashState {
        let mut warnings = Vec::new();
        let state = breaker.read(&mut warnings);
        assert!(warnings.is_empty(), "{warnings:?}");
        state
    }

    #[test]
    fn an_unfinished_start_is_seen_by_the_next_one() {
        let (_root, breaker) = breaker();
        assert_eq!(state(&breaker), CrashState::default());
        assert!(breaker
            .record(&plan(Renderer::Auto, DecisionReason::Preferred))
            .is_empty());
        assert_eq!(state(&breaker).crashed, Some(Renderer::Auto));
    }

    #[test]
    fn a_step_down_keeps_the_session_floor() {
        let (_root, breaker) = breaker();
        let reason = DecisionReason::PreviousCrash {
            crashed: Renderer::Auto,
        };
        breaker.record(&plan(Renderer::Gl, reason));
        assert_eq!(
            state(&breaker),
            CrashState {
                crashed: Some(Renderer::Gl),
                session_floor: Some(Renderer::Gl),
            }
        );
        breaker.record(&plan(
            Renderer::Lavapipe,
            DecisionReason::NoWindow { auto: true },
        ));
        assert_eq!(state(&breaker).session_floor, Some(Renderer::Lavapipe));
    }

    #[test]
    fn a_forced_renderers_no_window_relaunch_keeps_no_session_state() {
        let (_root, breaker) = breaker();
        breaker.record(&plan(Renderer::Gl, DecisionReason::NoWindow { auto: true }));
        breaker.record(&plan(
            Renderer::Lavapipe,
            DecisionReason::NoWindow { auto: false },
        ));
        assert_eq!(state(&breaker), CrashState::default());
    }

    #[test]
    fn notices_are_remembered_and_cleared_with_a_forced_renderer() {
        let (_root, breaker) = breaker();
        let dir = breaker.dir.as_ref().unwrap();
        assert_eq!(breaker.notice_shown(), None);
        write_state_file(dir, NOTICE_SHOWN, "Using software rendering\nBecause …").unwrap();
        assert_eq!(
            breaker.notice_shown().as_deref(),
            Some("Using software rendering\nBecause …")
        );
        breaker.record(&plan(Renderer::Vulkan, DecisionReason::Requested));
        assert_eq!(breaker.notice_shown(), None);
    }

    #[test]
    fn a_forced_renderer_clears_both_markers() {
        let (_root, breaker) = breaker();
        breaker.record(&plan(Renderer::Gl, DecisionReason::NoWindow { auto: true }));
        breaker.record(&plan(Renderer::Vulkan, DecisionReason::Requested));
        assert_eq!(state(&breaker), CrashState::default());
    }

    #[test]
    fn an_empty_or_invalid_starting_marker_still_counts_as_a_crash() {
        let (_root, breaker) = breaker();
        let dir = breaker.dir.as_ref().unwrap();
        for contents in ["", "metal\n"] {
            write_state_file(dir, STARTING_MARKER, contents).unwrap();
            let mut warnings = Vec::new();
            assert_eq!(breaker.read(&mut warnings).crashed, Some(Renderer::Auto));
            assert_eq!(warnings.len(), 1);
        }
        write_state_file(dir, SESSION_FLOOR, "metal\n").unwrap();
        let mut warnings = Vec::new();
        assert_eq!(breaker.read(&mut warnings).session_floor, None);
    }

    #[test]
    fn an_unusable_directory_turns_the_breaker_off_with_a_warning() {
        let off = Breaker {
            dir: Err("renderer crash breaker is off: no dir".to_owned()),
        };
        let mut warnings = Vec::new();
        assert_eq!(off.read(&mut warnings), CrashState::default());
        assert_eq!(
            off.record(&plan(Renderer::Auto, DecisionReason::Preferred)),
            ["renderer crash breaker is off: no dir"]
        );
        assert!(Breaker::disabled()
            .record(&plan(Renderer::Auto, DecisionReason::Preferred))
            .is_empty());
    }
}
