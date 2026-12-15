use std::fs;
use std::os::unix::fs::symlink;

use tempfile::TempDir;

use super::*;
use crate::steam::manifest::parse_manifest_full;

fn library(root: &TempDir, name: &str) -> SteamLibrary {
    let path = root.path().join(name);
    let steamapps_path = path.join("steamapps");
    fs::create_dir_all(&steamapps_path).unwrap();
    SteamLibrary {
        path,
        steamapps_path,
    }
}

fn write_manifest(library: &SteamLibrary, app_id: &str, build_id: &str) -> PathBuf {
    let path = app_manifest_path(&library.steamapps_path, app_id);
    fs::write(
        &path,
        format!("\"AppState\"\n{{\n  \"appid\" \"{app_id}\"\n  \"buildid\" \"{build_id}\"\n}}\n"),
    )
    .unwrap();
    path
}

#[test]
fn app_manifest_path_names_the_file_in_steamapps() {
    assert_eq!(
        app_manifest_path(Path::new("/lib/steamapps"), "12345"),
        PathBuf::from("/lib/steamapps/appmanifest_12345.acf")
    );
}

#[test]
fn candidates_cover_every_library_in_order() {
    let root = tempfile::tempdir().unwrap();
    let libraries = [library(&root, "a"), library(&root, "b")];

    let candidates: Vec<_> = app_manifest_candidates(&libraries, "7").collect();
    assert_eq!(
        candidates,
        vec![
            libraries[0].steamapps_path.join("appmanifest_7.acf"),
            libraries[1].steamapps_path.join("appmanifest_7.acf"),
        ]
    );
}

#[test]
fn installed_manifests_span_multiple_libraries_in_order() {
    let root = tempfile::tempdir().unwrap();
    let libraries = [
        library(&root, "a"),
        library(&root, "b"),
        library(&root, "c"),
    ];
    let second = write_manifest(&libraries[1], "7", "2");
    let third = write_manifest(&libraries[2], "7", "3");

    let found: Vec<_> = installed_app_manifests(&libraries, "7").collect();
    assert_eq!(found, vec![second, third]);
}

#[test]
fn missing_manifest_or_no_libraries_yields_nothing() {
    let root = tempfile::tempdir().unwrap();
    let libraries = [library(&root, "a")];
    write_manifest(&libraries[0], "7", "1");

    assert_eq!(installed_app_manifests(&libraries, "8").next(), None);
    assert_eq!(installed_app_manifests(&[], "7").next(), None);
}

#[test]
fn malformed_manifest_is_still_yielded_so_callers_can_fall_through() {
    let root = tempfile::tempdir().unwrap();
    let libraries = [library(&root, "a"), library(&root, "b")];
    write_manifest(&libraries[0], "7", "not-digits");
    write_manifest(&libraries[1], "7", "42");

    let found: Vec<_> = installed_app_manifests(&libraries, "7").collect();
    assert_eq!(found.len(), 2);
    assert!(parse_manifest_full(&found[0]).is_err());
    let first_parsed =
        installed_app_manifests(&libraries, "7").find_map(|path| parse_manifest_full(&path).ok());
    assert_eq!(first_parsed.unwrap().build_id, "42");
}

#[test]
fn only_regular_files_count_as_installed() {
    let root = tempfile::tempdir().unwrap();
    let libraries = [
        library(&root, "dir"),
        library(&root, "dangling"),
        library(&root, "linked"),
    ];
    fs::create_dir_all(app_manifest_path(&libraries[0].steamapps_path, "7")).unwrap();
    symlink(
        root.path().join("missing.acf"),
        app_manifest_path(&libraries[1].steamapps_path, "7"),
    )
    .unwrap();
    let target = root.path().join("real.acf");
    fs::write(&target, "").unwrap();
    let linked = app_manifest_path(&libraries[2].steamapps_path, "7");
    symlink(&target, &linked).unwrap();

    let found: Vec<_> = installed_app_manifests(&libraries, "7").collect();
    assert_eq!(found, vec![linked]);
}

#[test]
fn app_id_is_used_verbatim() {
    let root = tempfile::tempdir().unwrap();
    let libraries = [library(&root, "a")];
    write_manifest(&libraries[0], "10", "1");

    assert_eq!(installed_app_manifests(&libraries, " 10").next(), None);
    assert_eq!(installed_app_manifests(&libraries, "010").next(), None);
    assert_eq!(installed_app_manifests(&libraries, "").next(), None);
    assert!(installed_app_manifests(&libraries, "10").next().is_some());
}

#[test]
fn invalid_app_ids_are_never_joined_into_a_path() {
    let root = tempfile::tempdir().unwrap();
    let libraries = [library(&root, "a")];
    // Even a directory literally named `appmanifest_..` cannot route a
    // separator-bearing App ID out of `steamapps`.
    fs::create_dir_all(libraries[0].steamapps_path.join("appmanifest_..")).unwrap();
    fs::write(libraries[0].steamapps_path.join("x.acf"), "").unwrap();
    fs::write(libraries[0].path.join("x.acf"), "").unwrap();
    // Files named after the invalid IDs exist, so only validation skips them.
    write_manifest(&libraries[0], "abc", "1");
    write_manifest(&libraries[0], "1234567890123", "1");

    for app_id in ["../x", "/../../x", "abc", "1234567890123", "", " 10"] {
        assert_eq!(
            app_manifest_candidates(&libraries, app_id).next(),
            None,
            "{app_id:?}"
        );
        assert_eq!(
            installed_app_manifests(&libraries, app_id).next(),
            None,
            "{app_id:?}"
        );
    }
}

#[test]
fn the_longest_valid_app_id_is_looked_up() {
    let root = tempfile::tempdir().unwrap();
    let libraries = [library(&root, "a")];
    let path = write_manifest(&libraries[0], "123456789012", "1");

    assert_eq!(
        installed_app_manifests(&libraries, "123456789012").next(),
        Some(path)
    );
}
