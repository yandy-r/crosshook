//! Build facts for crash reports: the git revision and the pinned toolkit
//! versions (read from `Cargo.lock`, so they cannot drift from the build).

// Build script: runs in cargo at compile time, never on a UI thread.
#![allow(clippy::disallowed_methods)]

use std::path::Path;
use std::process::Command;

#[path = "../../gpui-compat.rs"]
mod gpui_compat;

fn main() {
    println!("cargo:rerun-if-env-changed=CROSSHOOK_GIT_REV");
    let rev = std::env::var("CROSSHOOK_GIT_REV")
        .ok()
        .filter(|rev| !rev.trim().is_empty())
        .or_else(git_rev)
        .unwrap_or_else(|| "unknown".to_owned());
    println!("cargo:rustc-env=CROSSHOOK_GIT_REV={}", rev.trim());

    let lock = gpui_compat::read_lockfile(env!("CARGO_MANIFEST_DIR"));
    let version = |name| gpui_compat::locked_version(&lock, name).unwrap_or("unknown");
    println!(
        "cargo:rustc-env=CROSSHOOK_TOOLKIT=gpui-pre {}, gpui-kit {}",
        version("gpui-pre"),
        version("gpui-kit")
    );
}

/// `git rev-parse --short=12 HEAD`, re-run when HEAD moves.
fn git_rev() -> Option<String> {
    let git = |args: &[&str]| {
        let output = Command::new("git").args(args).output().ok()?;
        output
            .status
            .success()
            .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
    };
    for watched in ["HEAD", "logs/HEAD"] {
        // A missing path would make cargo rerun this script on every build.
        if let Some(path) =
            git(&["rev-parse", "--git-path", watched]).filter(|path| Path::new(path).exists())
        {
            println!("cargo:rerun-if-changed={path}");
        }
    }
    git(&["rev-parse", "--short=12", "HEAD"]).filter(|rev| !rev.is_empty())
}
