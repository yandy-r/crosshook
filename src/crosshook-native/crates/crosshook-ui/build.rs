//! Build facts for crash reports: the git revision and the pinned toolkit
//! versions (read from `Cargo.lock`, so they cannot drift from the build).

// Build script: runs in cargo at compile time, never on a UI thread.
#![allow(clippy::disallowed_methods)]

use std::path::Path;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=CROSSHOOK_GIT_REV");
    let rev = std::env::var("CROSSHOOK_GIT_REV")
        .ok()
        .filter(|rev| !rev.trim().is_empty())
        .or_else(git_rev)
        .unwrap_or_else(|| "unknown".to_owned());
    println!("cargo:rustc-env=CROSSHOOK_GIT_REV={}", rev.trim());

    let lock = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock");
    println!("cargo:rerun-if-changed={}", lock.display());
    let lock = std::fs::read_to_string(&lock).unwrap_or_default();
    let version = |name| locked_version(&lock, name).unwrap_or("unknown");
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

/// The `version` of the `[[package]]` named `name` in a `Cargo.lock`.
fn locked_version<'a>(lock: &'a str, name: &str) -> Option<&'a str> {
    let needle = format!("name = \"{name}\"\n");
    let after = &lock[lock.find(&needle)? + needle.len()..];
    after.strip_prefix("version = \"")?.split('"').next()
}
