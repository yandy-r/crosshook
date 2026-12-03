//! The host session's X11 display (`DISPLAY`, `XAUTHORITY`) for children
//! spawned on the host.
//!
//! Inside the Flatpak sandbox `DISPLAY` never names a host display: with
//! `sockets=fallback-x11` on a Wayland session it is unset, and on an X11
//! session Flatpak remaps the host socket to `:99` with a sandbox-only
//! `XAUTHORITY`. Host children (`flatpak-spawn --host --clear-env`) therefore
//! need the values the host session uses, read on the host through the gateway.
//!
//! The lookup runs lazily on the first host spawn that needs it (never at
//! startup), is bounded by [`HOST_DISPLAY_LOOKUP_TIMEOUT`] and runs one at a
//! time. It only returns a display with a live X server (see
//! [`HOST_DISPLAY_SCRIPT`]). A success is cached, and each later use first
//! re-checks, inside the sandbox and without a host call, that its server
//! still listens ([`display_liveness`] on `/proc/net/unix`, which the sandbox
//! shares with the host through `--share=network`); a display whose server is
//! gone is dropped and looked up again, so an Xwayland restart on a new number
//! is followed without restarting CrossHook. A failure is cached for
//! [`HOST_DISPLAY_RETRY_AFTER`] so repeated spawns and previews do not each
//! pay for a lookup, then retried. Nothing polls: every check runs on demand.

use std::collections::BTreeSet;
use std::io::Read;
use std::path::Path;
use std::process::{Command as StdCommand, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::detect::is_flatpak;
use super::gateway::host_std_command_lifecycle_with;
use super::host_fs::drain_bounded_with;

/// Upper bound for one host lookup; the proxy (and, through `--watch-bus`, the
/// host shell) is killed when it is exceeded.
pub(crate) const HOST_DISPLAY_LOOKUP_TIMEOUT: Duration = Duration::from_secs(2);

/// How long a failed lookup is remembered before the next one is tried.
pub(crate) const HOST_DISPLAY_RETRY_AFTER: Duration = Duration::from_secs(30);

/// Longest `DISPLAY` value accepted from the host (a host name is at most 253
/// bytes, plus `:N.S`).
const MAX_DISPLAY_LEN: usize = 255;

/// Longest `XAUTHORITY` path accepted from the host (`PATH_MAX`).
const MAX_XAUTHORITY_LEN: usize = 4096;

/// Directory holding the host's X server sockets.
const X11_SOCKET_DIR: &str = "/tmp/.X11-unix";

/// The kernel's table of Unix sockets in the caller's network namespace.
pub(crate) const PROC_NET_UNIX: &str = "/proc/net/unix";

/// Most of `/proc/net/unix` read for a liveness check (a busy desktop has a
/// few thousand ~100-byte lines); anything past it counts as not listed.
const MAX_PROC_NET_UNIX_BYTES: u64 = 8 * 1024 * 1024;

/// Shortest gap between two liveness probes of the cached display, so the
/// burst of host-environment builds in one launch reads the table once.
pub(crate) const HOST_DISPLAY_PROBE_INTERVAL: Duration = Duration::from_secs(1);

/// `/proc/net/unix` `Flags` value of a listening socket (`__SO_ACCEPTCON`).
const LISTENING_FLAGS: &str = "00010000";

/// Host shell script, run as `sh -c <script> sh <socket dir> <proc net unix>`.
///
/// A display is live when a listening socket is bound to the path
/// `<socket dir>/X<N>` in `<proc net unix>`. A socket file left behind by a
/// crashed server is not listed there. Abstract `@<socket dir>/X<N>` names are
/// not accepted as proof: any local user can bind one. Prints two lines,
/// `DISPLAY` then `XAUTHORITY` (possibly empty):
///
/// - the host session's `DISPLAY`/`XAUTHORITY` when that display is live, or
///   cannot be checked (a TCP display; an unreadable table or no `awk`);
/// - otherwise the newest (by mtime; ties go to glob order) live socket in
///   `<socket dir>` that the current user owns (`-O`) and that is not a
///   symlink, as `:N` with no `XAUTHORITY`. A socket is only taken when it is
///   proven live, so this fallback never guesses.
///
/// Exits non-zero when neither yields a display.
const HOST_DISPLAY_SCRIPT: &str = r#"d=$1; t=$2; live=; checked=
if [ -r "$t" ] && command -v awk >/dev/null 2>&1; then
  live=" $(D="$d/X" awk 'BEGIN { ORS = " "; p = ENVIRON["D"] }
    $4 == "00010000" && substr($8, 1, length(p)) == p {
      n = substr($8, length(p) + 1); if (n ~ /^[0-9]+$/) print n }' "$t") "
  checked=1
fi
if [ -n "${DISPLAY-}" ]; then
  case $DISPLAY in
    :*) n=${DISPLAY#:}; n=${n%%.*}; ok=
        case $n in ''|*[!0-9]*) ;; *) case $live in *" $n "*) ok=1 ;; esac ;; esac
        if [ -z "$checked" ] || [ -n "$ok" ]; then
          printf '%s\n%s\n' "$DISPLAY" "${XAUTHORITY-}"; exit 0
        fi ;;
    *) printf '%s\n%s\n' "$DISPLAY" "${XAUTHORITY-}"; exit 0 ;;
  esac
fi
best=
for s in "$d"/X*; do
  [ -S "$s" ] && [ -O "$s" ] && [ ! -L "$s" ] || continue
  case $live in *" ${s##*/X} "*) ;; *) continue ;; esac
  if [ -z "$best" ] || [ "$s" -nt "$best" ]; then best=$s; fi
done
[ -n "$best" ] || exit 1
printf ':%s\n\n' "${best##*/X}""#;

/// The host session's X11 display as host children should see it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostX11Display {
    /// A validated `[host]:N[.S]` display name.
    pub display: String,
    /// The host session's X authority file, when it has one.
    pub xauthority: Option<String>,
}

/// Whether a display's X server is still there, as far as can be told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum X11Liveness {
    /// A listening socket is bound to the display's socket path.
    Live,
    /// Other X servers listen, but none for this display: its server is gone.
    Dead,
    /// Nothing can be proven: a TCP display, an unreadable socket table, or no
    /// X listener visible at all (a separate network namespace, or every X
    /// server is down, so there is nothing better to switch to).
    Unknown,
}

/// Lookup state: the cached success, the last failure, and whether the
/// failure was already logged at `warn`.
pub(crate) struct HostDisplayCache {
    state: Mutex<CacheState>,
    warned: AtomicBool,
}

struct CacheState {
    resolved: Option<HostX11Display>,
    last_failure: Option<Instant>,
    /// When the cached display may be probed again.
    next_probe_at: Option<Instant>,
}

impl HostDisplayCache {
    pub(crate) const fn new() -> Self {
        Self {
            state: Mutex::new(CacheState {
                resolved: None,
                last_failure: None,
                next_probe_at: None,
            }),
            warned: AtomicBool::new(false),
        }
    }
}

static CACHE: HostDisplayCache = HostDisplayCache::new();

/// The host session's X11 display when running inside Flatpak.
///
/// `None` means the host has no live X11 display, or the lookup failed or
/// timed out (retried after [`HOST_DISPLAY_RETRY_AFTER`]); callers must then
/// omit `DISPLAY`/`XAUTHORITY` instead of passing empty values. Outside
/// Flatpak there is no host boundary and this returns `None` without running
/// anything; use the process environment instead.
pub fn flatpak_host_x11_display() -> Option<HostX11Display> {
    if !is_flatpak() {
        return None;
    }
    resolve_cached(
        &CACHE,
        Instant::now(),
        |cached| {
            let table = read_proc_net_unix(PROC_NET_UNIX);
            display_liveness(&cached.display, table.as_deref(), X11_SOCKET_DIR)
        },
        || {
            lookup_host_display(host_display_lookup_command(
                true,
                X11_SOCKET_DIR,
                PROC_NET_UNIX,
            ))
        },
    )
}

/// Cache policy around `lookup`, with the clock and the liveness probe passed
/// in for tests.
///
/// A cached display is returned unless `liveness` reports it
/// [`X11Liveness::Dead`]; it is probed at most once per
/// [`HOST_DISPLAY_PROBE_INTERVAL`]. A dead display is dropped and looked up
/// again at once (outside the failure back-off, since this is a new
/// situation). When that lookup returns the same display (the host and the
/// sandbox disagree), it is kept without probing for
/// [`HOST_DISPLAY_RETRY_AFTER`], so a disagreement cannot turn every call
/// into a host lookup. The state lock is held across the probe and the
/// lookup, so concurrent callers wait for one lookup instead of each spawning
/// their own.
pub(crate) fn resolve_cached<P, F>(
    cache: &HostDisplayCache,
    now: Instant,
    liveness: P,
    lookup: F,
) -> Option<HostX11Display>
where
    P: FnOnce(&HostX11Display) -> X11Liveness,
    F: FnOnce() -> Option<HostX11Display>,
{
    let mut guard = cache
        .state
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let state = &mut *guard;
    let mut dead_display = None;
    if let Some(resolved) = &state.resolved {
        if state.next_probe_at.is_some_and(|at| now < at) {
            return Some(resolved.clone());
        }
        if liveness(resolved) != X11Liveness::Dead {
            state.next_probe_at = Some(now + HOST_DISPLAY_PROBE_INTERVAL);
            return Some(resolved.clone());
        }
        tracing::info!(
            display = %resolved.display,
            "cached host X11 display has no live server; looking it up again"
        );
        dead_display = state.resolved.take().map(|dead| dead.display);
        state.last_failure = None;
    } else if let Some(failed_at) = state.last_failure {
        if now.saturating_duration_since(failed_at) < HOST_DISPLAY_RETRY_AFTER {
            return None;
        }
    }
    match lookup() {
        Some(resolved) => {
            let probe_after = if dead_display.as_deref() == Some(resolved.display.as_str()) {
                HOST_DISPLAY_RETRY_AFTER
            } else {
                HOST_DISPLAY_PROBE_INTERVAL
            };
            state.last_failure = None;
            state.next_probe_at = Some(now + probe_after);
            state.resolved = Some(resolved.clone());
            Some(resolved)
        }
        None => {
            state.last_failure = Some(now);
            if cache.warned.swap(true, Ordering::Relaxed) {
                tracing::debug!("host X11 display lookup found no display; omitting DISPLAY");
            } else {
                tracing::warn!("host X11 display lookup found no display; omitting DISPLAY");
            }
            None
        }
    }
}

/// Reads at most [`MAX_PROC_NET_UNIX_BYTES`] of the socket table at `path`;
/// `None` when it cannot be read. Abstract socket names may hold any bytes,
/// so the text is decoded lossily rather than rejected.
pub(crate) fn read_proc_net_unix(path: &str) -> Option<String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(MAX_PROC_NET_UNIX_BYTES)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Display numbers with a listening socket bound to the path
/// `<socket_dir>/X<N>` in a `/proc/net/unix` table. Abstract names (`@…`)
/// are ignored: any local user can bind one.
pub(crate) fn listening_x11_displays(table: &str, socket_dir: &str) -> BTreeSet<u32> {
    let prefix = format!("{}/X", socket_dir.trim_end_matches('/'));
    table
        .lines()
        .skip(1)
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            if fields.nth(3) != Some(LISTENING_FLAGS) {
                return None;
            }
            let number = fields.nth(3)?.strip_prefix(prefix.as_str())?;
            if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            number.parse().ok()
        })
        .collect()
}

/// Whether the X server of a local `:N[.S]` display listens in `socket_dir`,
/// judged from a `/proc/net/unix` table (`None` when it could not be read).
pub(crate) fn display_liveness(
    display: &str,
    table: Option<&str>,
    socket_dir: &str,
) -> X11Liveness {
    let Some(number) = local_display_number(display) else {
        return X11Liveness::Unknown;
    };
    let Some(table) = table else {
        return X11Liveness::Unknown;
    };
    let live = listening_x11_displays(table, socket_dir);
    if live.is_empty() {
        X11Liveness::Unknown
    } else if live.contains(&number) {
        X11Liveness::Live
    } else {
        X11Liveness::Dead
    }
}

/// `N` of a local `:N[.S]` display; `None` for a TCP (`host:N`) display.
fn local_display_number(display: &str) -> Option<u32> {
    let rest = display.trim().strip_prefix(':')?;
    let number = rest.split_once('.').map_or(rest, |(number, _)| number);
    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    number.parse().ok()
}

/// The host lookup command: `sh -c <script>` through the lifecycle gateway
/// (`flatpak-spawn --host --watch-bus` inside Flatpak), with the host
/// session's own environment (no `--clear-env`), stdout piped. `socket_dir`
/// is the X socket directory and `proc_net_unix` the socket table the script
/// checks liveness against (parameters for tests).
pub(crate) fn host_display_lookup_command(
    flatpak: bool,
    socket_dir: &str,
    proc_net_unix: &str,
) -> StdCommand {
    let mut cmd = host_std_command_lifecycle_with("sh", flatpak);
    cmd.arg("-c")
        .arg(HOST_DISPLAY_SCRIPT)
        .arg("sh")
        .arg(socket_dir)
        .arg(proc_net_unix)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    cmd
}

/// Runs `cmd` with the bounded drain and parses what it printed.
pub(crate) fn lookup_host_display(cmd: StdCommand) -> Option<HostX11Display> {
    let cap = MAX_DISPLAY_LEN + MAX_XAUTHORITY_LEN + 4;
    let bytes = drain_bounded_with(cmd, cap, HOST_DISPLAY_LOOKUP_TIMEOUT).ok()?;
    parse_lookup_output(std::str::from_utf8(&bytes).ok()?)
}

/// Parses the script's `DISPLAY\nXAUTHORITY\n` output. An invalid display
/// rejects the whole result; an invalid or empty authority path is dropped.
pub(crate) fn parse_lookup_output(text: &str) -> Option<HostX11Display> {
    let mut lines = text.split('\n');
    let display = sanitize_display_value(lines.next()?)?;
    let xauthority = lines.next().and_then(sanitize_xauthority_path);
    Some(HostX11Display {
        display,
        xauthority,
    })
}

/// Accepts only a well-formed X11 display name, `[host]:N[.S]`, where `host`
/// is empty or made of ASCII letters, digits, `.`, `-` and `_`, and `N`/`S`
/// are decimal. Surrounding whitespace is trimmed; anything else (empty,
/// over-long, control characters, `unix/` forms, extra colons) is rejected,
/// because the value lands on the `flatpak-spawn --env=` argv.
pub(crate) fn sanitize_display_value(raw: &str) -> Option<String> {
    let value = raw.trim();
    if value.is_empty() || value.len() > MAX_DISPLAY_LEN {
        return None;
    }
    let (host, rest) = value.split_once(':')?;
    let host_ok = host
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
    let (display, screen) = match rest.split_once('.') {
        Some((display, screen)) => (display, Some(screen)),
        None => (rest, None),
    };
    let is_number = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    if host_ok && is_number(display) && screen.is_none_or(is_number) {
        Some(value.to_string())
    } else {
        None
    }
}

/// Accepts an absolute path with no control characters, bounded in length.
pub(crate) fn sanitize_xauthority_path(raw: &str) -> Option<String> {
    let value = raw.trim();
    let valid = !value.is_empty()
        && value.len() <= MAX_XAUTHORITY_LEN
        && Path::new(value).is_absolute()
        && !value.chars().any(char::is_control);
    valid.then(|| value.to_string())
}
