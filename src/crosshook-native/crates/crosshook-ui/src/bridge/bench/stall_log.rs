//! G6 stall producer: the bench-only log of foreground updates that overran one frame.
//!
//! Armed only in a bench process (`CROSSHOOK_BENCH=1`) whose `CROSSHOOK_BENCH_STALL_LOG` is an
//! absolute path; never user-reachable. The file is opened at startup ([`arm`], before the
//! window opens, so before READY) and starts with the [`HEADER`] line, so a missing file never
//! reads as zero stalls. Once armed, [`super::super::stall::time_update`] times every update,
//! release builds included, and appends one line per update slower than [`TEST_BUDGET`]:
//!
//! ```text
//! # crosshook-bench-stalls/1 threshold_us=16000
//! <end CLOCK_MONOTONIC ns> <elapsed µs> <label>
//! ```
//!
//! The label keeps `[A-Za-z0-9_:<>,]` (anything else becomes `_`, an empty label is `_`) and at
//! most [`MAX_LABEL_CHARS`] characters. After [`MAX_LINES`] lines one `# cap` line is written
//! and the log stops. The file is opened once (at [`arm`], or the first update if that runs
//! earlier): created `0600`, append-only, `O_NOFOLLOW`, and refused unless it is a regular file.
//! A bad value or a file that cannot be opened prints one `BENCH_ERROR: stall log: <reason>`
//! line (never the path) and leaves the producer off.
//!
//! Positive control: `CROSSHOOK_BENCH_INJECT_STALL_MS=<1..=1000>` (only when armed) makes the
//! first update that runs after READY was written sleep that long inside the timed region,
//! once per process.
//!
//! This is the one place the bridge writes and sleeps on gpui's foreground thread, on purpose:
//! it measures that thread, and it is inert outside a bench run.

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Duration;

use crate::bridge::stall::TEST_BUDGET;

pub(crate) const ENV_STALL_LOG: &str = "CROSSHOOK_BENCH_STALL_LOG";
pub(crate) const ENV_INJECT_STALL_MS: &str = "CROSSHOOK_BENCH_INJECT_STALL_MS";
/// Lines written before the `# cap` line.
pub(crate) const MAX_LINES: u32 = 10_000;
/// The longest label kept, in characters.
pub(crate) const MAX_LABEL_CHARS: usize = 200;
/// The first line of every stall log.
pub(crate) const HEADER: &str = "# crosshook-bench-stalls/1 threshold_us=16000\n";
/// The largest injected stall.
const MAX_INJECT_MS: u64 = 1000;

/// The raw environment the producer reads.
#[derive(Debug, Default)]
struct StallEnv {
    bench: bool,
    log: Option<OsString>,
    inject_ms: Option<OsString>,
}

impl StallEnv {
    fn from_process() -> Self {
        Self {
            bench: super::enabled(),
            log: std::env::var_os(ENV_STALL_LOG),
            inject_ms: std::env::var_os(ENV_INJECT_STALL_MS),
        }
    }
}

/// An armed producer's settings.
#[derive(Debug, PartialEq, Eq)]
struct StallConfig {
    path: PathBuf,
    inject: Option<Duration>,
}

/// Pure decision. `Ok(None)`: not a bench process or no log requested (an injection without a
/// log is ignored). An error disarms the producer.
fn parse_env(env: StallEnv) -> Result<Option<StallConfig>, String> {
    if !env.bench {
        return Ok(None);
    }
    let Some(path) = env.log.map(PathBuf::from) else {
        return Ok(None);
    };
    if !path.is_absolute() {
        return Err(format!("{ENV_STALL_LOG} must be an absolute path"));
    }
    let inject = env.inject_ms.map(|raw| parse_inject(&raw)).transpose()?;
    Ok(Some(StallConfig { path, inject }))
}

/// `1..=1000` decimal digits, exactly; no sign, no whitespace.
fn parse_inject(raw: &OsString) -> Result<Duration, String> {
    let error = || format!("{ENV_INJECT_STALL_MS} must be 1..={MAX_INJECT_MS}, got {raw:?}");
    let text = raw.to_str().ok_or_else(error)?;
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return Err(error());
    }
    let ms: u64 = text.parse().map_err(|_| error())?;
    if (1..=MAX_INJECT_MS).contains(&ms) {
        Ok(Duration::from_millis(ms))
    } else {
        Err(error())
    }
}

/// `label` with every character outside `[A-Za-z0-9_:<>,]` replaced by `_`, cut to
/// [`MAX_LABEL_CHARS`] characters; `_` when empty.
fn sanitize_label(label: &str) -> String {
    let clean: String = label
        .chars()
        .take(MAX_LABEL_CHARS)
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | ':' | '<' | '>' | ',') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if clean.is_empty() {
        "_".to_owned()
    } else {
        clean
    }
}

/// One log line, newline included.
/// Over [`TEST_BUDGET`] in the whole microseconds the line records, so every logged value is
/// above 16000 (a 16.0004 ms update is 16000 µs and is not a stall).
pub(crate) fn is_stall(elapsed: Duration) -> bool {
    elapsed.as_micros() > TEST_BUDGET.as_micros()
}

fn format_line(end_ns: u64, elapsed: Duration, label: &str) -> String {
    format!(
        "{end_ns} {} {}\n",
        elapsed.as_micros(),
        sanitize_label(label)
    )
}

/// Writes the over-budget lines and the cap.
#[derive(Debug)]
struct StallSink<W> {
    out: W,
    lines: u32,
    /// The cap line was written or a write failed: nothing more is written.
    done: bool,
}

impl<W: Write> StallSink<W> {
    /// A sink over `out`, after writing the [`HEADER`] line.
    fn start(mut out: W) -> io::Result<Self> {
        out.write_all(HEADER.as_bytes())?;
        Ok(Self {
            out,
            lines: 0,
            done: false,
        })
    }

    /// Records one update; only an update strictly slower than [`TEST_BUDGET`] writes.
    fn record(&mut self, end_ns: u64, elapsed: Duration, label: &str) -> io::Result<()> {
        if self.done || !is_stall(elapsed) {
            return Ok(());
        }
        let line = if self.lines >= MAX_LINES {
            self.done = true;
            "# cap\n".to_owned()
        } else {
            self.lines += 1;
            format_line(end_ns, elapsed, label)
        };
        let written = self.out.write_all(line.as_bytes());
        if written.is_err() {
            self.done = true;
        }
        written
    }
}

/// The positive control's one-shot stall.
#[derive(Debug)]
struct Injection(Option<Duration>);

impl Injection {
    /// The stall to apply now: once, on the first call after READY.
    fn take(&mut self, ready: bool) -> Option<Duration> {
        if ready {
            self.0.take()
        } else {
            None
        }
    }
}

#[derive(Debug)]
struct State {
    sink: StallSink<File>,
    injection: Injection,
}

/// The armed producer. Only gpui's foreground thread uses it; the lock is uncontended.
#[derive(Debug)]
pub(crate) struct StallLog(Mutex<State>);

static STALL_LOG: OnceLock<Option<StallLog>> = OnceLock::new();

/// Arms the producer at startup when the environment asks for it: reads the environment, opens
/// the file and writes its header. Call it on gpui's foreground thread before the window opens.
pub(crate) fn arm() {
    armed();
}

/// The producer when armed. The environment is read and the file opened on the first call;
/// later calls are one cached check.
pub(crate) fn armed() -> Option<&'static StallLog> {
    STALL_LOG.get_or_init(init).as_ref()
}

fn init() -> Option<StallLog> {
    let config = parse_env(StallEnv::from_process())
        .inspect_err(|error| eprintln!("BENCH_ERROR: stall log: {error}"))
        .ok()
        .flatten()?;
    // io::Error's text names the cause (errno), never the path.
    let sink = open_log(&config.path)
        .and_then(StallSink::start)
        .inspect_err(|error| eprintln!("BENCH_ERROR: stall log: {error}"))
        .ok()?;
    Some(StallLog(Mutex::new(State {
        sink,
        injection: Injection(config.inject),
    })))
}

/// Opens `path` for appending: created `0600`, never through a symlink, never a FIFO or device.
// Bench only: the one blocking open on the foreground thread, once per process.
#[allow(clippy::disallowed_methods)]
fn open_log(path: &std::path::Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        // O_NONBLOCK: a FIFO without a reader fails instead of blocking the open.
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    if file.metadata()?.file_type().is_file() {
        Ok(file)
    } else {
        Err(io::Error::other("not a regular file"))
    }
}

impl StallLog {
    /// The injected stall, applied inside the caller's timed region.
    // Bench only: the positive control deliberately stalls the foreground thread once.
    #[allow(clippy::disallowed_methods)]
    pub(crate) fn inject(&self) {
        let stall = self.lock().injection.take(super::ready_written());
        if let Some(stall) = stall {
            std::thread::sleep(stall);
        }
    }

    /// Records one timed update.
    pub(crate) fn record(&self, label: &str, elapsed: Duration) {
        if !is_stall(elapsed) {
            return;
        }
        let end_ns = super::monotonic_ns();
        if let Err(error) = self.lock().sink.record(end_ns, elapsed, label) {
            eprintln!("BENCH_ERROR: stall log: write failed: {error}");
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests;
