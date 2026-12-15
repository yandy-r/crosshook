//! Tests for the startup version scan's manifest lookup: the first
//! `appmanifest_<App ID>.acf` that is a regular file wins, in discovery order
//! (YAN-3287), and an invalid App ID finds nothing.

use std::fs;

use crosshook_core::steam::SteamLibrary;
use tempfile::TempDir;

use super::manifest_path_for_app;

fn library(root: &TempDir, name: &str) -> SteamLibrary {
    let path = root.path().join(name);
    let steamapps_path = path.join("steamapps");
    fs::create_dir_all(&steamapps_path).unwrap();
    SteamLibrary {
        path,
        steamapps_path,
    }
}

#[test]
fn returns_the_first_library_with_the_manifest() {
    let root = tempfile::tempdir().unwrap();
    let first = library(&root, "a");
    let second = library(&root, "b");
    let third = library(&root, "c");
    fs::write(second.steamapps_path.join("appmanifest_10.acf"), "").unwrap();
    fs::write(third.steamapps_path.join("appmanifest_10.acf"), "").unwrap();

    let found = manifest_path_for_app(&[first, second.clone(), third], "10");
    assert_eq!(
        found,
        Some(second.steamapps_path.join("appmanifest_10.acf"))
    );
}

#[test]
fn a_directory_named_like_the_manifest_falls_through_to_the_next_library() {
    let root = tempfile::tempdir().unwrap();
    let first = library(&root, "a");
    let second = library(&root, "b");
    fs::create_dir_all(first.steamapps_path.join("appmanifest_10.acf")).unwrap();
    let file = second.steamapps_path.join("appmanifest_10.acf");
    fs::write(&file, "").unwrap();

    assert_eq!(manifest_path_for_app(&[first, second], "10"), Some(file));
}

#[test]
fn a_fifo_named_like_the_manifest_is_never_picked() {
    let root = tempfile::tempdir().unwrap();
    let first = library(&root, "a");
    let second = library(&root, "b");
    let fifo = first.steamapps_path.join("appmanifest_10.acf");
    nix::unistd::mkfifo(&fifo, nix::sys::stat::Mode::S_IRWXU).unwrap();
    let file = second.steamapps_path.join("appmanifest_10.acf");
    fs::write(&file, "").unwrap();

    assert_eq!(manifest_path_for_app(&[first, second], "10"), Some(file));
}

#[test]
fn an_invalid_app_id_finds_nothing() {
    let root = tempfile::tempdir().unwrap();
    let only = library(&root, "a");
    fs::write(only.steamapps_path.join("appmanifest_abc.acf"), "").unwrap();

    assert_eq!(
        manifest_path_for_app(std::slice::from_ref(&only), "abc"),
        None
    );
}

#[test]
fn missing_manifest_is_none() {
    let root = tempfile::tempdir().unwrap();
    let only = library(&root, "a");
    fs::write(only.steamapps_path.join("appmanifest_10.acf"), "").unwrap();

    assert_eq!(
        manifest_path_for_app(std::slice::from_ref(&only), "11"),
        None
    );
    assert_eq!(manifest_path_for_app(&[], "10"), None);
}
