use crate::prefix_deps::runner::sanitize::{sanitize_stderr, summarize_tool_stderr};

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
