//! Characterization tests for the health check's live build id lookup
//! (YAN-1680): libraries are searched in order, and a manifest that is not a
//! regular file, fails to parse, or has an empty build id falls through to
//! the next library.

use std::fs;
use std::path::Path;

use crosshook_core::steam::SteamLibrary;
use tempfile::TempDir;

use super::manifest_build_id_from_libraries;

fn library(root: &TempDir, name: &str) -> SteamLibrary {
    let path = root.path().join(name);
    let steamapps_path = path.join("steamapps");
    fs::create_dir_all(&steamapps_path).unwrap();
    SteamLibrary {
        path,
        steamapps_path,
    }
}

fn write_manifest(library: &SteamLibrary, app_id: &str, build_id: &str) {
    write_raw(
        &library.steamapps_path,
        app_id,
        &format!(
            "\"AppState\"\n{{\n  \"appid\" \"{app_id}\"\n  \"buildid\" \"{build_id}\"\n  \"StateFlags\" \"4\"\n}}\n"
        ),
    );
}

fn write_raw(steamapps: &Path, app_id: &str, content: &str) {
    fs::write(steamapps.join(format!("appmanifest_{app_id}.acf")), content).unwrap();
}

#[test]
fn returns_the_build_id_of_the_first_library_with_the_manifest() {
    let root = tempfile::tempdir().unwrap();
    let first = library(&root, "a");
    let second = library(&root, "b");
    write_manifest(&first, "10", "111");
    write_manifest(&second, "10", "222");

    let found = manifest_build_id_from_libraries(&[first, second], "10");
    assert_eq!(found.as_deref(), Some("111"));
}

#[test]
fn falls_through_a_malformed_manifest_to_the_next_library() {
    let root = tempfile::tempdir().unwrap();
    let first = library(&root, "a");
    let second = library(&root, "b");
    write_manifest(&first, "10", "not-a-number");
    write_manifest(&second, "10", "222");

    let found = manifest_build_id_from_libraries(&[first, second], "10");
    assert_eq!(found.as_deref(), Some("222"));
}

#[test]
fn falls_through_an_empty_build_id_to_the_next_library() {
    let root = tempfile::tempdir().unwrap();
    let first = library(&root, "a");
    let second = library(&root, "b");
    write_raw(
        &first.steamapps_path,
        "10",
        "\"AppState\"\n{\n  \"appid\" \"10\"\n}\n",
    );
    write_manifest(&second, "10", "222");

    let found = manifest_build_id_from_libraries(&[first, second], "10");
    assert_eq!(found.as_deref(), Some("222"));
}

#[test]
fn an_empty_build_id_alone_is_none() {
    let root = tempfile::tempdir().unwrap();
    let only = library(&root, "a");
    write_raw(
        &only.steamapps_path,
        "10",
        "\"AppState\"\n{\n  \"appid\" \"10\"\n}\n",
    );

    assert_eq!(manifest_build_id_from_libraries(&[only], "10"), None);
}

#[test]
fn skips_a_directory_named_like_the_manifest() {
    let root = tempfile::tempdir().unwrap();
    let first = library(&root, "a");
    let second = library(&root, "b");
    fs::create_dir_all(first.steamapps_path.join("appmanifest_10.acf")).unwrap();
    write_manifest(&second, "10", "222");

    let found = manifest_build_id_from_libraries(&[first, second], "10");
    assert_eq!(found.as_deref(), Some("222"));
}

#[test]
fn missing_manifest_or_no_libraries_is_none() {
    let root = tempfile::tempdir().unwrap();
    let only = library(&root, "a");
    write_manifest(&only, "10", "111");

    assert_eq!(manifest_build_id_from_libraries(&[only], "20"), None);
    assert_eq!(manifest_build_id_from_libraries(&[], "10"), None);
}

#[test]
fn matches_the_app_id_verbatim() {
    let root = tempfile::tempdir().unwrap();
    let only = library(&root, "a");
    write_manifest(&only, "10", "111");

    // Callers trim; the lookup itself does not, and `10` is not `010`.
    assert_eq!(
        manifest_build_id_from_libraries(std::slice::from_ref(&only), " 10"),
        None
    );
    assert_eq!(manifest_build_id_from_libraries(&[only], "010"), None);
}
