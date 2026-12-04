//! The panic hook: on any panic it writes a crash report (version, toolkit,
//! renderer, session, panic, backtrace, recent log lines) through a
//! [`CrashSink`] and falls back to stderr when that fails. It never panics
//! itself: a panic inside a panic hook aborts the process.
//!
//! Toolkit-free and I/O-free: the sink (`crate::bridge::crash`) owns the
//! files and the redaction, this module only gathers and formats.

pub(crate) mod egl;
mod report;
mod session;

use std::backtrace::Backtrace;
use std::panic::PanicHookInfo;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex, TryLockError};

pub use report::{render_report, renderer_summary, PanicDetails, ReportFacts};
pub use session::{flatpak_runtime, native_summary, session_summary, NativeFacts};

/// CrossHook version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Git revision of the build (`unknown` outside a git checkout).
pub const GIT_REV: &str = env!("CROSSHOOK_GIT_REV");
/// The pinned toolkit versions, from `Cargo.lock`.
pub const TOOLKIT: &str = env!("CROSSHOOK_TOOLKIT");

/// Crash logs one run may write. A panic that something catches (a tokio
/// task, for example) also writes one, so a panic in a loop must not evict
/// the logs of earlier runs (the directory keeps 10).
pub const MAX_REPORTS_PER_RUN: usize = 3;

/// The adapter line recorded when the window opened.
static ADAPTER: Mutex<Option<String>> = Mutex::new(None);

/// Where crash reports go.
pub trait CrashSink: Send + Sync + 'static {
    /// The most recent log lines, oldest first. Must not block.
    fn recent_lines(&self) -> Vec<String>;
    /// `text` with home paths redacted.
    fn redact(&self, text: &str) -> String;
    /// Persists a redacted report; returns the log's display path.
    fn persist(&self, report: &str) -> Result<String, String>;
    /// Writes a line to stderr. Must ignore errors (`eprintln!` panics on a
    /// closed pipe, and a panic inside the hook aborts).
    fn stderr(&self, text: &str);
}

/// What the hook knows before any panic: renderer plan and session type.
#[derive(Debug, Default)]
pub struct CrashContext {
    /// [`renderer_summary`] of the plan Phase A applied.
    pub renderer: String,
    /// [`session_summary`] of the environment at startup.
    pub session: String,
    /// Reports written so far by this hook.
    written: AtomicUsize,
}

impl CrashContext {
    /// A context for the hook.
    pub fn new(renderer: String, session: String) -> Self {
        Self {
            renderer,
            session,
            written: AtomicUsize::new(0),
        }
    }
}

/// A crash from an earlier run the user has not dismissed yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrashNotice {
    /// The redacted report ("Copy report"); `None` when the log is gone.
    pub report: Option<String>,
    /// The crash log ("Open folder" reveals it).
    pub log_path: std::path::PathBuf,
}

/// Records the GPU adapter the window got, for later crash reports.
pub fn record_adapter(adapter: &str) {
    let mut slot = ADAPTER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    *slot = Some(adapter.to_owned());
}

/// The recorded adapter; never blocks (`None` while the lock is held).
pub fn recorded_adapter() -> Option<String> {
    match ADAPTER.try_lock() {
        Ok(slot) => slot.clone(),
        Err(TryLockError::Poisoned(slot)) => slot.into_inner().clone(),
        Err(TryLockError::WouldBlock) => None,
    }
}

/// The main window's scale factor as `f32` bits; `0` until a window opened.
static SCALE_FACTOR: AtomicU32 = AtomicU32::new(0);

/// Records the main window's scale factor for the diagnostics export.
pub fn record_scale_factor(scale: f32) {
    SCALE_FACTOR.store(scale.to_bits(), Ordering::Relaxed);
}

/// The recorded scale factor, if a window opened.
pub fn recorded_scale_factor() -> Option<f32> {
    match SCALE_FACTOR.load(Ordering::Relaxed) {
        0 => None,
        bits => Some(f32::from_bits(bits)),
    }
}

/// Installs the hook. The previous hook (Rust's default message on stderr)
/// still runs after the report is written.
pub fn install(context: CrashContext, sink: impl CrashSink) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if egl::mark_panic(info) {
            return;
        }
        handle_panic(&context, &sink, info);
        previous(info);
    }));
}

fn handle_panic(context: &CrashContext, sink: &dyn CrashSink, info: &PanicHookInfo<'_>) {
    if context.written.fetch_add(1, Ordering::Relaxed) >= MAX_REPORTS_PER_RUN {
        sink.stderr("CrossHook: crash log limit for this run reached; not writing another");
        return;
    }
    let facts = ReportFacts {
        version: VERSION,
        git_rev: GIT_REV,
        toolkit: TOOLKIT,
        renderer: &context.renderer,
        adapter: recorded_adapter(),
        session: &context.session,
        panic: PanicDetails::from_hook(info),
        backtrace: Backtrace::force_capture().to_string(),
        recent_lines: sink.recent_lines(),
    };
    let report = sink.redact(&render_report(&facts));
    match sink.persist(&report) {
        Ok(path) => sink.stderr(&format!("CrossHook crashed; the crash log is {path}")),
        Err(error) => sink.stderr(&format!(
            "CrossHook crashed and the crash log could not be written ({error}):\n{report}"
        )),
    }
}

/// Panics on purpose (`--crash-test`, debug builds only).
pub fn trigger_test_panic() -> ! {
    panic!("crash test requested with --crash-test");
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)] // joins panicking test threads, never a UI thread
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    #[derive(Clone, Default)]
    struct RecordingSink {
        persisted: Arc<Mutex<Vec<String>>>,
        attempted: Arc<Mutex<Vec<String>>>,
        fail: bool,
    }

    impl CrashSink for RecordingSink {
        fn recent_lines(&self) -> Vec<String> {
            vec!["INFO opened /home/tester/window".to_owned()]
        }
        fn redact(&self, text: &str) -> String {
            text.replace("/home/tester", "$HOME")
        }
        fn persist(&self, report: &str) -> Result<String, String> {
            self.attempted.lock().unwrap().push(report.to_owned());
            if self.fail {
                return Err("read-only".to_owned());
            }
            self.persisted.lock().unwrap().push(report.to_owned());
            Ok("$HOME/crash.log".to_owned())
        }
        fn stderr(&self, _text: &str) {}
    }

    /// Serializes the tests that swap the process-global hook.
    static HOOK_LOCK: Mutex<()> = Mutex::new(());

    /// Runs `handle_panic` from a real hook on a scratch thread; the global
    /// hook is restored before returning. Panics of concurrent tests may
    /// reach the sink too, so callers look for their own report.
    fn crash_through_hook(sink: RecordingSink) {
        let _guard = HOOK_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let context = CrashContext::new("renderer: auto".to_owned(), "type: wayland".to_owned());
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| handle_panic(&context, &sink, info)));
        let _ = std::thread::spawn(|| panic!("boom at /home/tester/game")).join();
        std::panic::set_hook(previous);
    }

    #[test]
    fn crash_hook_writes_a_redacted_report() {
        let sink = RecordingSink::default();
        crash_through_hook(sink.clone());
        let persisted = sink.persisted.lock().unwrap();
        let report = persisted
            .iter()
            .find(|report| report.contains("boom at"))
            .expect("the test's report");
        assert!(report.contains("message: boom at $HOME/game"), "{report}");
        assert!(report.contains("INFO opened $HOME/window"));
        assert!(report.contains("renderer: auto"));
        assert!(report.contains("type: wayland"));
        assert!(report.contains(&format!("version: {VERSION}")));
        assert!(!report.contains("/home/tester"));
    }

    #[test]
    fn crash_hook_survives_a_failing_sink() {
        let sink = RecordingSink {
            fail: true,
            ..RecordingSink::default()
        };
        // Must return normally (stderr fallback) instead of aborting.
        crash_through_hook(sink.clone());
        assert!(sink
            .attempted
            .lock()
            .unwrap()
            .iter()
            .any(|report| report.contains("boom at")));
        assert!(sink.persisted.lock().unwrap().is_empty());
    }

    #[test]
    fn crash_hook_writes_at_most_three_reports_per_run() {
        let sink = RecordingSink::default();
        let context = CrashContext::new(String::new(), String::new());
        let _guard = HOOK_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let previous = std::panic::take_hook();
        let hook_sink = sink.clone();
        std::panic::set_hook(Box::new(move |info| {
            handle_panic(&context, &hook_sink, info);
        }));
        for _ in 0..5 {
            let _ = std::thread::spawn(|| panic!("repeat")).join();
        }
        std::panic::set_hook(previous);
        assert_eq!(sink.attempted.lock().unwrap().len(), MAX_REPORTS_PER_RUN);
    }

    #[test]
    fn crash_build_facts_are_embedded() {
        assert!(TOOLKIT.starts_with("gpui-pre "), "{TOOLKIT}");
        assert!(!TOOLKIT.contains("unknown"), "{TOOLKIT}");
        assert!(!GIT_REV.is_empty());
    }
}
