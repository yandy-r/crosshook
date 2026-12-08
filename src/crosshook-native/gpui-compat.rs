//! Build-script support for the temporary YAN-906 toolkit split.

use std::path::Path;

pub fn read_lockfile(manifest_dir: &str) -> String {
    let path = Path::new(manifest_dir).join("../../Cargo.lock");
    println!("cargo:rerun-if-changed={}", path.display());
    let lock = std::fs::read_to_string(path).expect("read workspace Cargo.lock");
    println!("cargo:rustc-check-cfg=cfg(crosshook_gpui_legacy)");
    if locked_version(&lock, "gpui-pre") == Some("0.3.14") {
        println!("cargo:rustc-cfg=crosshook_gpui_legacy");
    }
    lock
}

/// The version of the package named `name` in Cargo.lock.
pub fn locked_version<'a>(lock: &'a str, name: &str) -> Option<&'a str> {
    let needle = format!("name = \"{name}\"\n");
    let after = &lock[lock.find(&needle)? + needle.len()..];
    after.strip_prefix("version = \"")?.split('"').next()
}
