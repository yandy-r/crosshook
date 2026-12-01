//! YAN-854 acceptance: the Currently Playing state is event-driven. Nothing in `crosshook-ui`
//! polls running profiles or ticks on a timer.

// Test driver: reads the crate's own sources on a test thread, never a UI thread.
#![allow(clippy::disallowed_methods)]

/// Acceptance: no polling timer for running profiles anywhere in `crosshook-ui`.
#[test]
fn nothing_polls_running_profiles() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
    let mut stack = vec![std::path::PathBuf::from(root)];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("read dir") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            if path.extension().is_none_or(|ext| ext != "rs")
                || path
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().ends_with("tests.rs"))
            {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("read");
            for needle in [
                "list_running_profiles",
                "Timer::interval",
                "tokio::time::interval",
            ] {
                assert!(!text.contains(needle), "{} uses {needle}", path.display());
            }
        }
    }
}
