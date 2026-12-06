use crate::prefix_deps::runner::sanitize::{sanitize_stderr, summarize_tool_stderr};
use crate::prefix_deps::runner::{
    wine_failure_hint, MSG_HINT_PREFIX_NOT_OWNED, MSG_HINT_WINE_CANNOT_START,
    MSG_HINT_WINE_SYSTEM_DLLS,
};
use crate::prefix_deps::PrefixDepsError;

#[test]
fn sanitize_stderr_replaces_home_paths() {
    let raw = "error: failed to open /home/user/.wine/drive_c/file.dll: no such file";
    let sanitized = sanitize_stderr(raw);
    assert!(
        !sanitized.contains("/home/"),
        "still contains path: {sanitized}"
    );
    assert!(sanitized.contains("<path>"), "no replacement: {sanitized}");
}

#[test]
fn sanitize_stderr_truncates_long_output() {
    let long = "error: ".to_string() + &"x".repeat(600);
    let sanitized = sanitize_stderr(&long);
    assert!(sanitized.ends_with("...(truncated)"));
    assert!(sanitized.len() <= 515); // 500 chars + "...(truncated)"
}

// YAN-3203: Wine's own error leads, not the tool's other output.
#[test]
fn summarize_tool_stderr_prefers_wine_error_lines() {
    let raw = "Executing cd /usr/bin\nHTTP/1.1 200 OK\nConnection: keep-alive\n\
               wine: could not load kernel32.dll, status c0000135\nmore noise\n";
    assert_eq!(
        summarize_tool_stderr(raw),
        "wine: could not load kernel32.dll, status c0000135"
    );
    assert_eq!(
        summarize_tool_stderr("error at /home/someone/x"),
        "error at <path>"
    );
}

// YAN-2846: common Wine start failures map to fixed, path-free hints.
#[test]
fn wine_failure_hint_names_common_causes_without_paths() {
    for raw in [
        "/home/u/Proton/files/bin/wine: error while loading shared libraries: libc.so.6",
        "sh: 1: /home/u/GE-Proton11-16/files/bin/wine: cannot execute: required file not found",
        "it looks like wine32 is missing, you should install it.",
    ] {
        assert_eq!(
            wine_failure_hint(raw),
            Some(MSG_HINT_WINE_CANNOT_START),
            "{raw}"
        );
    }
    assert_eq!(
        wine_failure_hint("noise\nwine: could not load kernel32.dll, status c0000135"),
        Some(MSG_HINT_WINE_SYSTEM_DLLS)
    );
    assert_eq!(
        wine_failure_hint("wine: '/home/u/pfx' is not owned by you"),
        Some(MSG_HINT_PREFIX_NOT_OWNED)
    );
    assert_eq!(wine_failure_hint("winetricks: unknown verb"), None);
    // A verb's own installer failing is not blamed on Proton's Wine.
    assert_eq!(
        wine_failure_hint("setup.exe: error while loading shared libraries: foo.dll"),
        None
    );
    assert_eq!(
        wine_failure_hint("0009:err:module:import_dll status c0000135"),
        None
    );
    // The last Wine failure wins.
    assert_eq!(
        wine_failure_hint(
            "wine: could not load kernel32.dll, status c0000135\n\
             /x/files/bin/wine: cannot execute: required file not found"
        ),
        Some(MSG_HINT_WINE_CANNOT_START)
    );
    for hint in [
        MSG_HINT_WINE_CANNOT_START,
        MSG_HINT_WINE_SYSTEM_DLLS,
        MSG_HINT_PREFIX_NOT_OWNED,
    ] {
        assert!(!hint.contains('/'), "hints carry no paths: {hint}");
    }
}

// YAN-2846: the failure text names the cause (or the log), never the output.
#[test]
fn process_failed_text_carries_the_hint_or_points_at_the_log() {
    let with_hint = PrefixDepsError::ProcessFailed {
        exit_code: Some(1),
        stderr: "<path>: cannot execute: required file not found".into(),
        hint: Some(MSG_HINT_WINE_CANNOT_START),
    }
    .to_string();
    assert_eq!(
        with_hint,
        format!("process failed (exit code 1): {MSG_HINT_WINE_CANNOT_START}")
    );
    let without = PrefixDepsError::ProcessFailed {
        exit_code: None,
        stderr: "secret output".into(),
        hint: None,
    }
    .to_string();
    assert_eq!(
        without,
        "process failed (no exit code); the tool's output is in the CrossHook log"
    );
    assert!(!with_hint.contains("omitted") && !without.contains("secret"));
}
