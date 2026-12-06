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

/// Markers (matched case-insensitively) of each fixed hint, first match wins.
const FAILURE_HINTS: &[(&[&str], &str)] = &[
    (
        &[
            "wine32 is missing",
            "could not exec the wine loader",
            "error while loading shared libraries",
            "ld-linux.so.2",
            "cannot execute: required file not found",
            "cannot execute binary file",
            "exec format error",
            "bad elf interpreter",
        ],
        MSG_HINT_WINE_CANNOT_START,
    ),
    (
        &["could not load kernel32.dll", "c0000135"],
        MSG_HINT_WINE_SYSTEM_DLLS,
    ),
    (&["is not owned by you"], MSG_HINT_PREFIX_NOT_OWNED),
];

/// A fixed, path-free hint for a common reason a Wine tool run failed, read
/// from its raw output; `None` when the output matches no known cause. The
/// output itself is never part of the hint.
pub fn wine_failure_hint(output: &str) -> Option<&'static str> {
    let output = output.to_ascii_lowercase();
    FAILURE_HINTS
        .iter()
        .find(|(markers, _)| markers.iter().any(|marker| output.contains(marker)))
        .map(|(_, hint)| *hint)
}
