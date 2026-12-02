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
//! time. A success is cached for the process lifetime; a failure is cached for
//! [`HOST_DISPLAY_RETRY_AFTER`] so repeated spawns and previews do not each pay
//! for a lookup, then retried.

use std::path::Path;
use std::process::{Command as StdCommand, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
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

/// Host shell script, run as `sh -c <script> sh <socket dir>`. Prints two
/// lines, `DISPLAY` then `XAUTHORITY` (possibly empty), from the host session
/// environment; when that has no `DISPLAY`, falls back to the first entry in
/// the socket directory (`$1`) that is a socket owned by the current user
/// (`-O`), printed as `:N` with no `XAUTHORITY`. Exits non-zero when neither
/// yields a display.
const HOST_DISPLAY_SCRIPT: &str = "if [ -n \"${DISPLAY-}\" ]; then \
     printf '%s\\n%s\\n' \"$DISPLAY\" \"${XAUTHORITY-}\"; exit 0; fi; \
     for s in \"$1\"/X*; do \
     if [ -S \"$s\" ] && [ -O \"$s\" ]; then printf ':%s\\n\\n' \"${s##*/X}\"; exit 0; fi; \
     done; exit 1";

/// The host session's X11 display as host children should see it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostX11Display {
    /// A validated `[host]:N[.S]` display name.
    pub display: String,
    /// The host session's X authority file, when it has one.
    pub xauthority: Option<String>,
}

/// Lookup state: the cached success, the last failure, and whether the
/// failure was already logged at `warn`.
pub(crate) struct HostDisplayCache {
    resolved: OnceLock<HostX11Display>,
    last_failure: Mutex<Option<Instant>>,
    warned: AtomicBool,
}

impl HostDisplayCache {
    pub(crate) const fn new() -> Self {
        Self {
            resolved: OnceLock::new(),
            last_failure: Mutex::new(None),
            warned: AtomicBool::new(false),
        }
    }
}

static CACHE: HostDisplayCache = HostDisplayCache::new();

/// The host session's X11 display when running inside Flatpak.
///
/// `None` means the host has no usable X11 display, or the lookup failed or
/// timed out (retried after [`HOST_DISPLAY_RETRY_AFTER`]); callers must then
/// omit `DISPLAY`/`XAUTHORITY` instead of passing empty values. Outside
/// Flatpak there is no host boundary and this returns `None` without running
/// anything; use the process environment instead.
pub fn flatpak_host_x11_display() -> Option<HostX11Display> {
    if !is_flatpak() {
        return None;
    }
    resolve_cached(&CACHE, Instant::now(), || {
        lookup_host_display(host_display_lookup_command(true, X11_SOCKET_DIR))
    })
}

/// Cache policy around `lookup`, with the clock passed in for tests.
///
/// The failure lock is held across the lookup, so concurrent first callers
/// wait for one lookup instead of each spawning their own.
pub(crate) fn resolve_cached<F>(
    cache: &HostDisplayCache,
    now: Instant,
    lookup: F,
) -> Option<HostX11Display>
where
    F: FnOnce() -> Option<HostX11Display>,
{
    if let Some(resolved) = cache.resolved.get() {
        return Some(resolved.clone());
    }
    let mut last_failure = cache
        .last_failure
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(resolved) = cache.resolved.get() {
        return Some(resolved.clone());
    }
    if let Some(failed_at) = *last_failure {
        if now.saturating_duration_since(failed_at) < HOST_DISPLAY_RETRY_AFTER {
            return None;
        }
    }
    match lookup() {
        Some(resolved) => {
            *last_failure = None;
            Some(cache.resolved.get_or_init(|| resolved).clone())
        }
        None => {
            *last_failure = Some(now);
            if cache.warned.swap(true, Ordering::Relaxed) {
                tracing::debug!("host X11 display lookup found no display; omitting DISPLAY");
            } else {
                tracing::warn!("host X11 display lookup found no display; omitting DISPLAY");
            }
            None
        }
    }
}

/// The host lookup command: `sh -c <script>` through the lifecycle gateway
/// (`flatpak-spawn --host --watch-bus` inside Flatpak), with the host
/// session's own environment (no `--clear-env`), stdout piped. `socket_dir`
/// is the X socket directory for the fallback (a parameter for tests).
pub(crate) fn host_display_lookup_command(flatpak: bool, socket_dir: &str) -> StdCommand {
    let mut cmd = host_std_command_lifecycle_with("sh", flatpak);
    cmd.arg("-c")
        .arg(HOST_DISPLAY_SCRIPT)
        .arg("sh")
        .arg(socket_dir)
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
