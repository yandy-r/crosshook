//! `/proc/*/environ` scan for processes whose Wine prefix is a given prefix,
//! and the local `SIGKILL` sweeps built on it (one pass, or until clear).
//!
//! Only the values of `WINEPREFIX` and `STEAM_COMPAT_DATA_PATH` are
//! considered, compared as canonical paths (symlinked aliases such as
//! `/home` → `/var/home` match; sibling paths and unrelated variables such as
//! `HOME` never do).

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crosshook_core::platform::is_flatpak;
use nix::errno::Errno;
use nix::sys::signal::{kill, Signal};
use nix::unistd::Pid;

use crosshook_core::prefix_deps::runner::CHECK_SCOPE_ENV;

use super::host_sweep::{sweep_on_host, sweep_scope_on_host};

/// Environment variables whose value names a process's Wine prefix (or its
/// Proton compat-data root, whose `pfx` child is the prefix).
const PREFIX_ENV_KEYS: [&[u8]; 2] = [b"WINEPREFIX", b"STEAM_COMPAT_DATA_PATH"];

/// The canonical forms a prefix can be referenced by.
pub(super) struct PrefixTarget {
    /// The prefix itself.
    path: PathBuf,
    /// Its `pfx` child (when the target is a compat-data root).
    pfx: PathBuf,
}

impl PrefixTarget {
    /// `None` for an empty path.
    pub(super) fn new(prefix_path: &Path) -> Option<Self> {
        if prefix_path.as_os_str().is_empty() {
            return None;
        }
        Some(Self {
            path: canonical_or_raw(prefix_path),
            pfx: canonical_or_raw(&prefix_path.join("pfx")),
        })
    }

    /// Whether the env value `value` names this prefix: the same canonical
    /// path, the compat-data root whose `pfx` is the prefix, or the `pfx` of
    /// the target compat-data root. `cache` memoizes canonicalization per
    /// value within one scan.
    fn matches(&self, value: &Path, cache: &mut HashMap<PathBuf, (PathBuf, PathBuf)>) -> bool {
        if !value.is_absolute() {
            return false;
        }
        let (canonical, canonical_pfx) = cache.entry(value.to_path_buf()).or_insert_with(|| {
            (
                canonical_or_raw(value),
                canonical_or_raw(&value.join("pfx")),
            )
        });
        *canonical == self.path || *canonical_pfx == self.path || *canonical == self.pfx
    }
}

fn canonical_or_raw(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Whether a `NUL`-separated environ block references `target` through one of
/// [`PREFIX_ENV_KEYS`].
pub(super) fn environ_references_prefix(
    environ: &[u8],
    target: &PrefixTarget,
    cache: &mut HashMap<PathBuf, (PathBuf, PathBuf)>,
) -> bool {
    environ.split(|b| *b == b'\0').any(|entry| {
        let Some(eq) = entry.iter().position(|b| *b == b'=') else {
            return false;
        };
        let (key, value) = (&entry[..eq], &entry[eq + 1..]);
        PREFIX_ENV_KEYS.contains(&key) && target.matches(Path::new(OsStr::from_bytes(value)), cache)
    })
}

/// Pids of every visible process whose `WINEPREFIX` or
/// `STEAM_COMPAT_DATA_PATH` names the prefix, without signalling anything.
///
/// Errors reading individual `/proc` entries are skipped — exited processes,
/// kernel threads and processes of other users are expected to fail and are
/// not actionable. An empty path or an unreadable `/proc` yields no pids.
/// Under Flatpak only the sandbox `/proc` is visible, so callers must not
/// treat an empty result as "unused" there.
pub fn processes_using_prefix(prefix_path: &Path) -> Vec<u32> {
    scan_prefix(prefix_path).unwrap_or_default()
}

/// [`processes_using_prefix`], but `None` when `/proc` itself could not be
/// read, so a caller deciding whether the prefix is unused can fail closed.
pub(super) fn scan_prefix(prefix_path: &Path) -> Option<Vec<u32>> {
    scan_prefix_scoped(prefix_path, None)
}

/// Whether a `NUL`-separated environ block holds exactly the entry `entry`
/// (`KEY=VALUE`).
pub(super) fn environ_has_entry(environ: &[u8], entry: &[u8]) -> bool {
    environ
        .split(|b| *b == b'\0')
        .any(|candidate| candidate == entry)
}

/// The environ entry that marks a scoped check's processes.
fn scope_entry(scope: &str) -> Vec<u8> {
    format!("{CHECK_SCOPE_ENV}={scope}").into_bytes()
}

/// Wine processes a whole prefix shares (`/proc/<pid>/comm`, which the
/// kernel truncates to 15 bytes). A scoped sweep spares the check's own ones
/// while anything outside the scope uses the prefix: a game or install that
/// started meanwhile attached to them. `sweep.sh` keeps the same list.
pub(super) const SHARED_WINE_PROCESSES: [&str; 7] = [
    "wineserver",
    "services.exe",
    "winedevice.exe",
    "plugplay.exe",
    "explorer.exe",
    "svchost.exe",
    "rpcss.exe",
];

/// One process that uses the scanned prefix.
struct PrefixUser {
    pid: u32,
    /// Whether it carries the scope entry (always, for an unscoped scan).
    in_scope: bool,
}

/// [`scan_prefix`] narrowed, when `scope` is set, to processes that also
/// carry [`CHECK_SCOPE_ENV`] with that value: a strict subset of the prefix's
/// users, so a scoped sweep never reaches what a prefix sweep would not.
/// While any user is outside the scope, the scope's
/// [`SHARED_WINE_PROCESSES`] are left out too.
pub(super) fn scan_prefix_scoped(prefix_path: &Path, scope: Option<&str>) -> Option<Vec<u32>> {
    let scope = scope.map(scope_entry);
    let users = scan_prefix_users(prefix_path, scope.as_deref())?;
    let shared = users.iter().any(|user| !user.in_scope);
    Some(
        users
            .into_iter()
            .filter(|user| user.in_scope && !(shared && is_shared_wine_process(user.pid)))
            .map(|user| user.pid)
            .collect(),
    )
}

/// Every visible process using the prefix, marked by whether it carries
/// `scope` (an exact environ entry; `None` puts every user in scope). `None`
/// when `/proc` is unreadable.
fn scan_prefix_users(prefix_path: &Path, scope: Option<&[u8]>) -> Option<Vec<PrefixUser>> {
    let Some(target) = PrefixTarget::new(prefix_path) else {
        return Some(Vec::new());
    };
    let proc_dir = match std::fs::read_dir("/proc") {
        Ok(dir) => dir,
        Err(error) => {
            tracing::warn!(%error, "processes_using_prefix: unable to read /proc");
            return None;
        }
    };
    let mut cache = HashMap::new();
    let users = proc_dir
        .flatten()
        .filter_map(|entry| {
            let pid = entry
                .file_name()
                .to_str()
                .filter(|name| !name.is_empty() && name.bytes().all(|b| b.is_ascii_digit()))?
                .parse::<u32>()
                .ok()?;
            let environ = std::fs::read(entry.path().join("environ")).ok()?;
            environ_references_prefix(&environ, &target, &mut cache).then(|| PrefixUser {
                pid,
                in_scope: scope.is_none_or(|scope| environ_has_entry(&environ, scope)),
            })
        })
        .collect();
    Some(users)
}

/// Whether `pid`'s `comm` names one of [`SHARED_WINE_PROCESSES`]. An
/// unreadable `comm` (the process exited) is not shared.
fn is_shared_wine_process(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/comm"))
        .is_ok_and(|comm| SHARED_WINE_PROCESSES.contains(&comm.trim_end_matches('\n')))
}

/// CrossHook's own pid and every ancestor up to init: never signalled.
pub(super) fn protected_pids() -> HashSet<u32> {
    let mut protected = HashSet::new();
    let mut pid = std::process::id();
    while pid > 0 && protected.insert(pid) {
        let Some(parent) = parent_pid(pid) else {
            break;
        };
        pid = parent;
    }
    protected
}

/// Field 4 of `/proc/<pid>/stat` (after the parenthesized command name).
fn parent_pid(pid: u32) -> Option<u32> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    stat.get(stat.rfind(')')? + 1..)?
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()
}

/// What [`sweep_prefix_until_clear`] found once it stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrefixSweep {
    /// No process (other than CrossHook and its ancestors) uses the prefix.
    Clear,
    /// `survivors` processes still used the prefix when the grace ran out.
    /// Zero survivors means the sweep could not tell (an unreadable `/proc`,
    /// or a host sweep that did not report): callers fail closed.
    Incomplete {
        /// How many processes were still using the prefix.
        survivors: usize,
    },
}

/// How often [`sweep_prefix_until_clear`] rescans `/proc`.
pub(super) const SWEEP_POLL_INTERVAL: Duration = Duration::from_millis(50);

/// `SIGKILL`s every process using the prefix (see
/// [`kill_processes_using_prefix`]) and rescans until none is left or
/// `grace` elapsed, killing late arrivals on each pass.
///
/// Processes that left the job's process group (`setsid`: wineserver, Wine
/// GUI processes, umu-run and pressure-vessel children) are only reachable
/// this way. Never signals CrossHook or its ancestors. Under Flatpak, where
/// the job's processes run on the host, the sweep runs on the host through
/// the gateway (see [`super::host_sweep`]). Blocking; call it on the blocking
/// pool.
pub fn sweep_prefix_until_clear(prefix_path: &Path, grace: Duration) -> PrefixSweep {
    sweep_prefix_until_clear_with(prefix_path, is_flatpak(), &protected_pids(), grace)
}

/// [`sweep_prefix_until_clear`] with an explicit Flatpak decision and set of
/// pids that are never signalled locally (the host sweep protects its own
/// ancestry).
pub(super) fn sweep_prefix_until_clear_with(
    prefix_path: &Path,
    flatpak: bool,
    protected: &HashSet<u32>,
    grace: Duration,
) -> PrefixSweep {
    if flatpak {
        return sweep_on_host(prefix_path, grace);
    }
    sweep_with_scan(prefix_path, protected, grace, scan_prefix)
}

/// [`sweep_prefix_until_clear_with`] over an explicit scan (`None`: `/proc`
/// unreadable). A failed scan proves nothing, so it ends the sweep as
/// [`PrefixSweep::Incomplete`] with no counted survivors.
pub(super) fn sweep_with_scan(
    prefix_path: &Path,
    protected: &HashSet<u32>,
    grace: Duration,
    scan: impl Fn(&Path) -> Option<Vec<u32>>,
) -> PrefixSweep {
    let deadline = Instant::now() + grace;
    loop {
        let Some(survivors) = scan(prefix_path) else {
            return PrefixSweep::Incomplete { survivors: 0 };
        };
        let survivors = without_protected(survivors, protected);
        if survivors.is_empty() {
            return PrefixSweep::Clear;
        }
        if Instant::now() >= deadline {
            tracing::warn!(
                survivors = survivors.len(),
                prefix = %prefix_path.display(),
                "prefix sweep: processes still use the prefix after the grace"
            );
            return PrefixSweep::Incomplete {
                survivors: survivors.len(),
            };
        }
        kill_pids(prefix_path, &survivors);
        std::thread::sleep(
            SWEEP_POLL_INTERVAL.min(deadline.saturating_duration_since(Instant::now())),
        );
    }
}

/// `SIGKILL`s the processes of one scoped check (those using the prefix that
/// carry [`CHECK_SCOPE_ENV`]` = scope`) and rescans until none is left or
/// `grace` elapsed. Unlike [`sweep_prefix_until_clear`] it never signals
/// another process on the prefix (a running game, an install), and while one
/// exists it also spares the check's [`SHARED_WINE_PROCESSES`] (that process
/// may have attached to the wineserver the check started), so it is safe for
/// the read-only check, which holds no prefix key. Under Flatpak it runs
/// on the host. Blocking; call it on the blocking pool.
pub fn sweep_scope_until_clear(prefix_path: &Path, scope: &str, grace: Duration) -> PrefixSweep {
    sweep_scope_until_clear_with(prefix_path, scope, is_flatpak(), &protected_pids(), grace)
}

/// [`sweep_scope_until_clear`] with an explicit Flatpak decision and set of
/// pids that are never signalled locally.
pub(super) fn sweep_scope_until_clear_with(
    prefix_path: &Path,
    scope: &str,
    flatpak: bool,
    protected: &HashSet<u32>,
    grace: Duration,
) -> PrefixSweep {
    if flatpak {
        return sweep_scope_on_host(prefix_path, scope, grace);
    }
    sweep_with_scan(prefix_path, protected, grace, |prefix| {
        scan_prefix_scoped(prefix, Some(scope))
    })
}

/// `pids` minus `protected`.
fn without_protected(pids: Vec<u32>, protected: &HashSet<u32>) -> Vec<u32> {
    pids.into_iter()
        .filter(|pid| !protected.contains(pid))
        .collect()
}

/// `SIGKILL`s `pids`; a pid that is already gone is not an error.
fn kill_pids(prefix_path: &Path, pids: &[u32]) {
    let target_str = prefix_path.to_string_lossy();
    for pid in pids {
        let Ok(raw) = i32::try_from(*pid) else {
            continue;
        };
        tracing::info!(pid = %pid, prefix = %target_str, "kill_processes_using_prefix: SIGKILL");
        match kill(Pid::from_raw(raw), Signal::SIGKILL) {
            Ok(()) | Err(Errno::ESRCH) => {}
            Err(error) => {
                tracing::warn!(pid = %pid, %error, "kill_processes_using_prefix: kill failed");
            }
        }
    }
}

/// `SIGKILL`s every process found by [`processes_using_prefix`], locally,
/// except CrossHook itself and its ancestors: one pass, without waiting for
/// the processes to go. Under Flatpak the pass runs on the host (see
/// [`super::host_sweep`]).
pub fn kill_processes_using_prefix(prefix_path: &Path) {
    kill_processes_using_prefix_with(prefix_path, is_flatpak(), &protected_pids());
}

/// [`kill_processes_using_prefix`] with an explicit Flatpak decision and set
/// of pids that are never signalled.
pub(super) fn kill_processes_using_prefix_with(
    prefix_path: &Path,
    flatpak: bool,
    protected: &HashSet<u32>,
) {
    if flatpak {
        sweep_on_host(prefix_path, SWEEP_POLL_INTERVAL);
        return;
    }
    let pids = without_protected(processes_using_prefix(prefix_path), protected);
    if pids.is_empty() {
        return;
    }
    kill_pids(prefix_path, &pids);
    tracing::info!(
        killed = pids.len(),
        prefix = %prefix_path.to_string_lossy(),
        "kill_processes_using_prefix: kill sweep complete"
    );
}
