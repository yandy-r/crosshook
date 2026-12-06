/// Remove ANSI escape sequences from runner output.
fn strip_ansi_codes(raw: &str) -> String {
    let mut result = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            for c2 in chars.by_ref() {
                if c2.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            result.push(c);
        }
    }
    result
}

/// Strip absolute filesystem paths from stderr before user display.
///
/// Replaces path-looking tokens (starting with `/home/`, `/tmp/`, `/var/`) with `<path>`.
/// This is a simple character-scan approach -- no regex dependency required.
pub(super) fn sanitize_stderr(raw: &str) -> String {
    let raw = strip_ansi_codes(raw);
    let prefixes: &[&str] = &["/home/", "/tmp/", "/var/"];
    let mut result = String::with_capacity(raw.len());
    let mut i = 0;
    let bytes = raw.as_bytes();
    while i < bytes.len() {
        let remaining = &raw[i..];
        let mut matched = false;
        for &prefix in prefixes {
            if remaining.starts_with(prefix) {
                // Consume the path token up to the next whitespace or colon.
                let end = remaining
                    .find(|c: char| c.is_whitespace() || c == ':')
                    .unwrap_or(remaining.len());
                result.push_str("<path>");
                i += end;
                matched = true;
                break;
            }
        }
        if !matched {
            // Advance one character safely.
            let ch_len = raw[i..].chars().next().map(char::len_utf8).unwrap_or(1);
            result.push_str(&raw[i..i + ch_len]);
            i += ch_len;
        }
    }
    // Truncate to prevent huge error messages (character-safe).
    if result.chars().count() > 500 {
        let truncated: String = result.chars().take(500).collect();
        format!("{truncated}...(truncated)")
    } else {
        result
    }
}

/// The sanitized stderr of a failed Wine tool run, led by Wine's own error
/// lines (`wine: …`, e.g. "could not load kernel32.dll") when it printed any,
/// so they are not lost behind the tool's other output and the length cap.
pub(super) fn summarize_tool_stderr(raw: &str) -> String {
    let wine_errors: Vec<&str> = raw
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("wine:"))
        .collect();
    if wine_errors.is_empty() {
        sanitize_stderr(raw)
    } else {
        sanitize_stderr(&wine_errors.join("; "))
    }
}

/// Sanitize a single runner output line for UI display.
pub fn sanitize_output_for_ui(raw: &str) -> String {
    sanitize_stderr(raw)
}

/// Hint when Proton's Wine binary itself could not start (a missing 32-bit
/// loader or library, or a binary the host cannot execute).
pub const MSG_HINT_WINE_CANNOT_START: &str =
    "Proton's Wine could not start: check the 32-bit runtime libraries (such as 32-bit glibc)";
/// Hint when Wine started but could not load its own system DLLs.
pub const MSG_HINT_WINE_SYSTEM_DLLS: &str = "Proton's Wine could not load its system DLLs: the prefix may belong to a different or removed Proton build";
/// Hint when Wine refused a prefix owned by another user.
pub const MSG_HINT_PREFIX_NOT_OWNED: &str = "Wine refused the prefix because another user owns it";

/// Markers of a Wine binary that could not start, matched only on a line
/// that names Wine (its binary path or a `wine:` message), so a verb's own
/// installer failing the same way is not blamed on Proton's Wine.
const CANNOT_START_MARKERS: &[&str] = &[
    "wine32 is missing",
    "could not exec the wine loader",
    "error while loading shared libraries",
    "cannot execute: required file not found",
    "cannot execute binary file",
    "exec format error",
    "bad elf interpreter",
];

/// A fixed, path-free hint for a common reason a Wine tool run failed, read
/// from its raw output; `None` when the output matches no known cause. Only
/// Wine's own lines count: a cannot-start marker on a line naming Wine, a
/// missing-DLL status or ownership refusal on a `wine:` line. The last
/// matching line wins (the failure is usually near the end). The output
/// itself is never part of the hint.
pub fn wine_failure_hint(output: &str) -> Option<&'static str> {
    output.lines().rev().find_map(|line| {
        let line = line.trim().to_ascii_lowercase();
        if !line.contains("wine") {
            return None;
        }
        if CANNOT_START_MARKERS
            .iter()
            .any(|marker| line.contains(marker))
        {
            return Some(MSG_HINT_WINE_CANNOT_START);
        }
        if !line.starts_with("wine:") {
            return None;
        }
        if line.contains("could not load kernel32.dll") || line.contains("c0000135") {
            Some(MSG_HINT_WINE_SYSTEM_DLLS)
        } else if line.contains("is not owned by you") {
            Some(MSG_HINT_PREFIX_NOT_OWNED)
        } else {
            None
        }
    })
}
