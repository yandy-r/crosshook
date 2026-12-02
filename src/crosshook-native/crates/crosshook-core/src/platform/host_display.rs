//! The host session's X11 `DISPLAY` for children spawned on the host.
//!
//! Inside the Flatpak sandbox `DISPLAY` never names a host display: with
//! `sockets=fallback-x11` on a Wayland session it is unset, and on an X11
//! session Flatpak remaps the host socket to `:99` inside the sandbox. Host
//! children (`flatpak-spawn --host --clear-env`) therefore need the value the
//! host session uses, read on the host through the gateway.
//!
//! The lookup runs lazily on the first host spawn that needs it (never at
//! startup), is bounded by [`HOST_DISPLAY_LOOKUP_TIMEOUT`], and only a
//! successful result is cached for the process lifetime: a failed lookup is
//! retried on the next spawn rather than pinning a missing display.

use std::process::{Command as StdCommand, Stdio};
use std::sync::OnceLock;
use std::time::Duration;

use super::detect::is_flatpak;
use super::gateway::host_std_command_lifecycle_with;
use super::host_fs::drain_bounded_with;

/// Upper bound for one host `DISPLAY` lookup; the proxy (and, through
/// `--watch-bus`, the host shell) is killed when it is exceeded.
pub(crate) const HOST_DISPLAY_LOOKUP_TIMEOUT: Duration = Duration::from_secs(2);

/// Longest `DISPLAY` value accepted from the host (a host name is at most 253
/// bytes, plus `:N.S`).
const MAX_DISPLAY_LEN: usize = 255;

/// Host shell script: print the session's `DISPLAY`; when the session
/// environment has none, fall back to the first X socket in `/tmp/.X11-unix`
/// that is a socket owned by the current user (`-O`), printed as `:N`. Exits
/// non-zero when neither yields a display.
const HOST_DISPLAY_SCRIPT: &str =
    "if [ -n \"${DISPLAY-}\" ]; then printf '%s' \"$DISPLAY\"; exit 0; fi; \
     for s in /tmp/.X11-unix/X*; do \
     if [ -S \"$s\" ] && [ -O \"$s\" ]; then printf ':%s' \"${s##*/X}\"; exit 0; fi; \
     done; exit 1";

static CACHED_HOST_DISPLAY: OnceLock<String> = OnceLock::new();

/// The host session's `DISPLAY` when running inside Flatpak.
///
/// Returns the cached value after the first successful lookup. `None` means
/// the host has no usable X11 display (or the lookup failed or timed out);
/// callers must then omit `DISPLAY` instead of passing an empty value.
/// Outside Flatpak there is no host boundary and this returns `None`; use the
/// process environment instead.
pub fn flatpak_host_display() -> Option<String> {
    if !is_flatpak() {
        return None;
    }
    if let Some(cached) = CACHED_HOST_DISPLAY.get() {
        return Some(cached.clone());
    }
    let resolved = lookup_host_display(host_display_lookup_command(true));
    match resolved {
        Some(display) => Some(CACHED_HOST_DISPLAY.get_or_init(|| display).clone()),
        None => {
            tracing::warn!("host DISPLAY lookup found no X11 display; omitting DISPLAY");
            None
        }
    }
}

/// The host lookup command: `sh -c <script>` through the lifecycle gateway
/// (`flatpak-spawn --host --watch-bus` inside Flatpak), with the host
/// session's own environment (no `--clear-env`), stdout piped.
pub(crate) fn host_display_lookup_command(flatpak: bool) -> StdCommand {
    let mut cmd = host_std_command_lifecycle_with("sh", flatpak);
    cmd.arg("-c")
        .arg(HOST_DISPLAY_SCRIPT)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    cmd
}

/// Runs `cmd` with the bounded drain and validates what it printed.
pub(crate) fn lookup_host_display(cmd: StdCommand) -> Option<String> {
    let bytes = drain_bounded_with(cmd, MAX_DISPLAY_LEN + 1, HOST_DISPLAY_LOOKUP_TIMEOUT).ok()?;
    let text = std::str::from_utf8(&bytes).ok()?;
    sanitize_display_value(text)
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
