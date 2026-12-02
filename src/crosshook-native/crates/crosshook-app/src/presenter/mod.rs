//! Presenter helpers: user-facing message sanitization (home-path redaction).

use std::path::Path;

use crosshook_core::fs_util::{is_path_name_char, redact_home};

/// Renders paths inside the current home directory using the legacy `~/`
/// form. Lexical path-component matching preserves the health IPC contract.
pub fn display_path_tilde(path: &str) -> String {
    display_path_tilde_with_home(path, std::env::var("HOME").ok().as_deref())
}

fn display_path_tilde_with_home(path: &str, home: Option<&str>) -> String {
    match home {
        Some(home) => {
            let path = Path::new(path);
            match path.strip_prefix(Path::new(home)) {
                Ok(suffix) if suffix.as_os_str().is_empty() => "~/".to_string(),
                Ok(suffix) => format!("~/{}", suffix.display()),
                Err(_) => path.display().to_string(),
            }
        }
        None => path.to_string(),
    }
}

/// Undoes [`display_path_tilde`]: a leading `~/` (or a bare `~`) becomes the
/// current home directory. Any other path, and every path when `HOME` is
/// unset or empty, is returned unchanged. Paths a display-sanitized response
/// carried (for example migration suggestions) go through this before they
/// are used on disk again.
pub fn expand_display_tilde(path: &str) -> String {
    expand_display_tilde_with_home(path, std::env::var("HOME").ok().as_deref())
}

fn expand_display_tilde_with_home(path: &str, home: Option<&str>) -> String {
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
    scrub_generic_home(&sanitize_with_home(message, home))
}

/// Renders `path` for display with `home` redacted to `$HOME`.
///
/// Only whole path components match: a neighbour such as `/home/user2` (or
/// `/home/userñ`) is left intact when `home` is `/home/user`. A `/home/<user>`
/// home also covers its canonical Fedora alias `/var/home/<user>`. `None` or
/// an empty `home` falls back to generic `/home/<user>` scrubbing.
/// Deterministic: no environment access. Lexical: no canonicalization, symlink
/// resolution, or filesystem access.
pub fn sanitize_display_path_with_home(path: &Path, home: Option<&Path>) -> String {
    let text = path.to_string_lossy();
    match home {
        Some(home) if !home.as_os_str().is_empty() => {
            sanitize_with_home(&text, &home.to_string_lossy())
        }
        _ => scrub_generic_home(&text),
    }
}

/// Redacts `home` in `message` at path-component boundaries; see
/// [`redact_home`]. Deterministic: no environment access.
pub(crate) fn sanitize_with_home(message: &str, home: &str) -> String {
    redact_home(message, home, HOME_PLACEHOLDER)
}

/// Generic fallback scrubbing `/home/<user>` and its canonical Fedora alias
/// `/var/home/<user>`: rewrites them to `$HOME`, keeping the suffix.
fn scrub_generic_home(message: &str) -> String {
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
        // Trailing dots are sentence punctuation, not part of the component.
        let name_end = name_start
            + message[name_start..name_start + name_len]
                .trim_end_matches('.')
                .len();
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
