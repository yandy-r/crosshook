//! The prefix sweep under Flatpak, run on the host.
//!
//! Inside the sandbox CrossHook sees only its own `/proc` and cannot signal
//! host pids, but the jobs' Wine processes run on the host (through
//! `flatpak-spawn --host`). So the sweep runs there too: the POSIX `sh`
//! script `sweep.sh` is started through the host-tool gateway
//! ([`host_std_command_lifecycle`], i.e. `flatpak-spawn --host --watch-bus`)
//! and does what the local sweep does, with the same matching rules. It never
//! signals itself, its ancestors, or any process that carries `FLATPAK_ID`
//! (a sandboxed process: CrossHook itself, or another Flatpak app).
//! CrossHook's host-side launcher chain (`flatpak run`, `bwrap`, the shell
//! that started it) is not protected by pid: it is spared only because it
//! does not carry the job's prefix in `WINEPREFIX`/`STEAM_COMPAT_DATA_PATH`.
//!
//! A check's sweep passes a third argument, the scope entry
//! (`CROSSHOOK_PREFIX_CHECK_SCOPE=<scope>`): the script then signals only
//! processes that also carry exactly that environ entry, a strict subset of
//! the prefix sweep.
//!
//! The prefix is passed in host form (see [`normalize_flatpak_host_path`]),
//! the form the job's Wine processes got. Anything short of a successful
//! exit with the script's final verdict (the host command could not start,
//! exited early or non-zero, could not trust its scan, printed garbage or
//! hung) is reported as
//! [`PrefixSweep::Incomplete`] with no counted survivors, so callers fail
//! closed and keep a throwaway prefix.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crosshook_core::platform::{host_std_command_lifecycle, normalize_flatpak_host_path};
use crosshook_core::prefix_deps::runner::CHECK_SCOPE_ENV;

use super::sweep::{PrefixSweep, SWEEP_POLL_INTERVAL};

/// The host-side sweep script (`sh -c`), kept as a file so ShellCheck lints it.
const HOST_SWEEP_SCRIPT: &str = include_str!("sweep.sh");

/// `$0` of the script on the host (shown by `ps`).
const HOST_SWEEP_NAME: &str = "crosshook-prefix-sweep";

/// How long, beyond the grace, the host command may take to start, scan and
/// report before it is killed and the sweep counted as incomplete. It fits the
/// 1 s of slack in the app's shutdown bound (`App::DEFAULT_SHUTDOWN_TIMEOUT`).
const HOST_SWEEP_OVERHEAD: Duration = Duration::from_secs(1);

/// How often the host command is polled for exit.
const WAIT_POLL_INTERVAL: Duration = Duration::from_millis(10);

/// Sweeps `prefix_path` on the host: `SIGKILL`s every process using it and
/// rescans until none is left or `grace` elapsed (see the module docs).
/// Blocking; call it on the blocking pool.
pub(super) fn sweep_on_host(prefix_path: &Path, grace: Duration) -> PrefixSweep {
    sweep_on_host_with(
        &host_form(prefix_path),
        None,
        grace,
        host_std_command_lifecycle("sh"),
        grace + HOST_SWEEP_OVERHEAD,
    )
}

/// [`sweep_on_host`] narrowed to the processes that carry the check scope
/// marker `scope` (see [`super::sweep::sweep_scope_until_clear`]).
pub(super) fn sweep_scope_on_host(prefix_path: &Path, scope: &str, grace: Duration) -> PrefixSweep {
    sweep_on_host_with(
        &host_form(prefix_path),
        Some(scope),
        grace,
        host_std_command_lifecycle("sh"),
        grace + HOST_SWEEP_OVERHEAD,
    )
}

/// `prefix_path` as the host names it (document-portal and `/run/host`
/// paths mapped back); a non-UTF-8 path is passed unchanged.
fn host_form(prefix_path: &Path) -> PathBuf {
    prefix_path.to_str().map_or_else(
        || prefix_path.to_path_buf(),
        |path| PathBuf::from(normalize_flatpak_host_path(path)),
    )
}

/// [`sweep_on_host`] (narrowed to `scope` when set) through `launcher` (a
/// command that runs `sh` with the arguments appended), killed after
/// `timeout`.
pub(super) fn sweep_on_host_with(
    prefix_path: &Path,
    scope: Option<&str>,
    grace: Duration,
    mut launcher: Command,
    timeout: Duration,
) -> PrefixSweep {
    let prefix = prefix_path.display().to_string();
    launcher
        .arg("-c")
        .arg(HOST_SWEEP_SCRIPT)
        .arg(HOST_SWEEP_NAME)
        .arg(prefix_path)
        .arg(passes_for(grace).to_string());
    if let Some(scope) = scope {
        launcher.arg(format!("{CHECK_SCOPE_ENV}={scope}"));
    }
    launcher
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let Some(report) = run_bounded(launcher, timeout) else {
        return PrefixSweep::Incomplete { survivors: 0 };
    };
    for pid in report
        .lines()
        .filter_map(|line| line.strip_prefix("killed "))
    {
        tracing::info!(pid = %pid, %prefix, "host prefix sweep: SIGKILL");
    }
    match parse_report(&report) {
        Some(sweep) => {
            if let PrefixSweep::Incomplete { survivors } = sweep {
                tracing::warn!(
                    survivors,
                    %prefix,
                    "host prefix sweep: processes still use the prefix after the grace"
                );
            }
            sweep
        }
        None => {
            tracing::warn!(%prefix, report = %report.trim(), "host prefix sweep: no verdict");
            PrefixSweep::Incomplete { survivors: 0 }
        }
    }
}

/// Runs `command` to completion and returns its stdout, or `None` when it
/// could not start, exited unsuccessfully or did not exit within `timeout`
/// (it is then killed; under Flatpak `--watch-bus` takes the host process
/// down with the proxy).
fn run_bounded(mut command: Command, timeout: Duration) -> Option<String> {
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            tracing::warn!(%error, "host prefix sweep: could not start the host command");
            return None;
        }
    };
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(WAIT_POLL_INTERVAL),
            Ok(None) => {
                tracing::warn!("host prefix sweep: timed out; killing the host command");
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            Err(error) => {
                tracing::warn!(%error, "host prefix sweep: waiting for the host command failed");
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    let mut report = String::new();
    // The report is a few short lines (each killed pid once), far below the
    // pipe buffer, so reading after the exit cannot have blocked the script.
    child.stdout.take()?.read_to_string(&mut report).ok()?;
    if !status.success() {
        tracing::warn!(%status, report = %report.trim(), "host prefix sweep: host command failed");
        return None;
    }
    Some(report)
}

/// The script's verdict: its last non-empty line must be `clear` or
/// `survivors <n>`; anything else (`error …`, no verdict) is `None`.
pub(super) fn parse_report(report: &str) -> Option<PrefixSweep> {
    let verdict = report.lines().rev().find(|line| !line.trim().is_empty())?;
    match verdict.trim().split_once(' ') {
        None if verdict.trim() == "clear" => Some(PrefixSweep::Clear),
        Some(("survivors", count)) => count
            .parse()
            .ok()
            .map(|survivors| PrefixSweep::Incomplete { survivors }),
        _ => None,
    }
}

/// Kill passes that cover `grace` at the local sweep's poll interval
/// (rounded up; zero grace only reports).
pub(super) fn passes_for(grace: Duration) -> u32 {
    let interval = SWEEP_POLL_INTERVAL.as_millis();
    u32::try_from(grace.as_millis().div_ceil(interval)).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod scope_tests;
#[cfg(test)]
mod tests;
