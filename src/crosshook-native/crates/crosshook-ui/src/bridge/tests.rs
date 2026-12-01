// Source scans for the layering test; tests never run on a UI thread.
#![allow(clippy::disallowed_methods)]

use std::path::{Path, PathBuf};

/// Every `.rs` file under `dir`, recursively.
fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("read source dir") {
            let path = entry.expect("dir entry").path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                files.push(path);
            }
        }
    }
    files
}

/// AGENTS.md native UI rule: only `src/bridge/` reaches the app or core crates.
#[test]
fn core_calls_stay_in_bridge() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let bridge = src.join("bridge");
    let banned = [concat!("crosshook", "_core"), concat!("crosshook", "_app")];
    let offenders: Vec<_> = rust_files(&src)
        .into_iter()
        .filter(|path| !path.starts_with(&bridge))
        .filter(|path| {
            let text = std::fs::read_to_string(path).expect("read source");
            banned.iter().any(|name| text.contains(name))
        })
        .collect();
    assert!(
        offenders.is_empty(),
        "app/core used outside bridge: {offenders:?}"
    );
}

#[test]
fn guard_panics_on_the_ui_thread_only() {
    // The only caller of `mark_ui_thread` in this test binary.
    super::runtime::mark_ui_thread();
    assert!(std::panic::catch_unwind(super::runtime::assert_off_ui_thread).is_err());
    std::thread::spawn(super::runtime::assert_off_ui_thread)
        .join()
        .expect("a worker thread passes the guard");
}

/// `[ui].renderer` (core) and the UI's `Renderer` must accept the same values.
#[test]
fn renderer_spellings_match_the_settings_enum() {
    use crate::platform::renderer::Renderer;
    use crosshook_core::settings::UiRenderer;
    for renderer in Renderer::ALL {
        let setting = UiRenderer::parse(renderer.as_str()).expect("core accepts every UI value");
        assert_eq!(setting.as_str(), renderer.as_str());
    }
    for setting in [
        UiRenderer::Auto,
        UiRenderer::Vulkan,
        UiRenderer::Gl,
        UiRenderer::Lavapipe,
        UiRenderer::LlvmpipeGl,
    ] {
        assert!(Renderer::parse(setting.as_str()).is_some(), "{setting:?}");
    }
}
