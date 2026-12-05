//! Presenter helpers: user-facing message sanitization (home-path redaction).

use std::path::Path;

use crosshook_core::fs_util::{is_path_name_char, redact_home, redact_home_path, HomeBoundary};
use crosshook_core::platform::home_to_tilde;

/// Renders paths inside the current home directory using the legacy `~/`
/// form. Lexical path-component matching preserves the health IPC contract.
pub fn display_path_tilde(path: &str) -> String {
    display_path_tilde_with_home(path, std::env::var("HOME").ok().as_deref())
}

pub(crate) fn display_path_tilde_with_home(path: &str, home: Option<&str>) -> String {
    home.map_or_else(|| path.to_owned(), |home| home_to_tilde(path, home))
}

/// Expands a leading `~/` (or a bare `~`) using the current home directory.
/// Any other path, and every path when `HOME` is unset or empty, keeps its
/// spelling. Paths passed back by migration suggestions are expanded before I/O.
pub fn expand_display_tilde(path: &str) -> String {
    expand_display_tilde_with_home(path, std::env::var("HOME").ok().as_deref())
}

pub(crate) fn expand_display_tilde_with_home(path: &str, home: Option<&str>) -> String {
    let Some(home) = home.filter(|home| !home.is_empty()) else {
        return path.to_string();
    };
    if path == "~" || path == "~/" {
        return home.to_string();
    }
    match path.strip_prefix("~/") {
        Some(rest) => Path::new(home).join(rest).display().to_string(),
        None => path.to_string(),
    }
}

/// Placeholder substituted for the redacted home directory.
pub(crate) const HOME_PLACEHOLDER: &str = "$HOME";

/// Redacts the `HOME` environment value in `message` at path-component
/// boundaries, then always scrubs remaining generic `/home/<user>` and
/// `/var/home/<user>` components — other users' home paths stay private too.
pub(crate) fn sanitize_message(message: &str) -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    sanitize_message_with_home(message, &home)
}

/// Deterministic core of [`sanitize_message`]: explicit `home` redaction
/// followed by the generic `/home/<user>` and `/var/home/<user>` scrub.
pub(crate) fn sanitize_message_with_home(message: &str, home: &str) -> String {
    scrub_generic_home(&sanitize_with_home(message, home), HomeBoundary::Message)
}

/// Renders `path` for display with `home` redacted to `$HOME`.
///
/// Only whole path components match: a neighbour such as `/home/user2` (or
/// `/home/userñ`, or the dot-final `/home/user.`) is left intact when `home` is
/// `/home/user`: a dot inside a path is part of the component, never sentence
/// punctuation as in free-form message sanitizing. A `/home/<user>`
/// home also covers its canonical Fedora alias `/var/home/<user>`. `None` or
/// an empty `home` falls back to generic `/home/<user>` scrubbing, which
/// redacts the whole other-user component, trailing dots included.
/// Deterministic: no environment access. Lexical: no canonicalization, symlink
/// resolution, or filesystem access.
pub fn sanitize_display_path_with_home(path: &Path, home: Option<&Path>) -> String {
    let text = path.to_string_lossy();
    match home {
        Some(home) if !home.as_os_str().is_empty() => {
            redact_home_path(&text, &home.to_string_lossy(), HOME_PLACEHOLDER)
        }
        _ => scrub_generic_home(&text, HomeBoundary::Path),
    }
}

/// Redacts `home` in `message` at path-component boundaries; see
/// [`redact_home`]. Deterministic: no environment access.
pub(crate) fn sanitize_with_home(message: &str, home: &str) -> String {
    redact_home(message, home, HOME_PLACEHOLDER)
}

/// Generic fallback scrubbing `/home/<user>` and its canonical Fedora alias
/// `/var/home/<user>`: rewrites them to `$HOME`, keeping the suffix. With
/// [`HomeBoundary::Message`], trailing dots of the user component are kept as
/// sentence punctuation; with [`HomeBoundary::Path`] they are redacted with it.
fn scrub_generic_home(message: &str, boundary: HomeBoundary) -> String {
    const HOME_PREFIX: &str = "/home/";
    const VAR_SEGMENT: &str = "/var";
    let mut out = String::with_capacity(message.len());
    let mut cursor = 0;
    while let Some(offset) = message[cursor..].find(HOME_PREFIX) {
        let home_at = cursor + offset;
        // `/var/home/…` is the `/home/…` alias; widen the match window.
        let start = if home_at >= VAR_SEGMENT.len()
            && message.get(home_at - VAR_SEGMENT.len()..home_at) == Some(VAR_SEGMENT)
        {
            home_at - VAR_SEGMENT.len()
        } else {
            home_at
        };
        if message[..start]
            .chars()
            .next_back()
            .is_some_and(is_path_name_char)
        {
            // Mid-word occurrence such as `x/home/…`; not a home path.
            out.push_str(&message[cursor..home_at + HOME_PREFIX.len()]);
            cursor = home_at + HOME_PREFIX.len();
            continue;
        }
        let name_start = home_at + HOME_PREFIX.len();
        let name_len = message[name_start..]
            .find(|c: char| !is_path_name_char(c))
            .unwrap_or(message.len() - name_start);
        let name = &message[name_start..name_start + name_len];
        let name_end = name_start
            + match boundary {
                // Trailing dots are sentence punctuation, not part of the component.
                HomeBoundary::Message => name.trim_end_matches('.').len(),
                // `.` and `..` are navigation, not a user component.
                HomeBoundary::Path if matches!(name, "." | "..") => 0,
                HomeBoundary::Path => name.len(),
            };
        if name_end == name_start {
            // `/home/` with no user component follows; leave alone.
            out.push_str(&message[cursor..name_start]);
            cursor = name_start;
            continue;
        }
        out.push_str(&message[cursor..start]);
        out.push_str(HOME_PLACEHOLDER);
        cursor = name_end;
    }
    out.push_str(&message[cursor..]);
    out
}

#[cfg(test)]
mod tests;
