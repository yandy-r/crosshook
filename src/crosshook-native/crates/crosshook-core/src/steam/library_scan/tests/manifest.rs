use std::fs;
use std::os::unix::fs::symlink;

use tempfile::tempdir;

use super::super::manifest_entry::{
    list_manifest_paths, read_manifest_entry, ManifestErrorKind, MAX_MANIFESTS_PER_LIBRARY,
};
use super::Library;

fn write_named_manifest(library: &Library, name: &str) -> std::path::PathBuf {
    let path = library.steamapps().join("appmanifest_5.acf");
    fs::write(
        &path,
        format!(
            "\"AppState\"\n{{\n  \"appid\" \"5\"\n  \"name\" \"{name}\"\n  \"installdir\" \"Dir5\"\n  \"StateFlags\" \"4\"\n}}\n"
        ),
    )
    .expect("manifest");
    path
}

#[test]
fn manifest_names_are_sanitized() {
    let library = Library::new();
    let path = write_named_manifest(&library, "  Hello\u{7}\t  \u{1b}World \u{0}  ");

    let entry = read_manifest_entry(&path).expect("entry");

    assert_eq!(entry.name, "Hello World");
}

#[test]
fn manifest_names_are_truncated_on_a_char_boundary() {
    let library = Library::new();
    let path = write_named_manifest(&library, &"é".repeat(400));

    let entry = read_manifest_entry(&path).expect("entry");

    assert_eq!(entry.name, "é".repeat(256));
}

#[test]
fn a_name_that_is_empty_after_sanitizing_falls_back_to_the_install_dir() {
    let library = Library::new();
    let path = write_named_manifest(&library, "\u{7}\u{7}");

    let entry = read_manifest_entry(&path).expect("entry");

    assert_eq!(entry.name, "Dir5");
}

#[test]
fn symlink_and_fifo_manifest_paths_are_unreadable() {
    let library = Library::new();
    let outside = tempdir().expect("outside");
    let target = outside.path().join("real.acf");
    fs::write(
        &target,
        "\"AppState\" { \"appid\" \"21\" \"name\" \"L\" \"installdir\" \"L\" \"StateFlags\" \"4\" }",
    )
    .expect("target");
    let link = library.steamapps().join("appmanifest_21.acf");
    symlink(&target, &link).expect("link");
    let fifo = library.steamapps().join("appmanifest_22.acf");
    nix::unistd::mkfifo(&fifo, nix::sys::stat::Mode::S_IRWXU).expect("fifo");

    for path in [link, fifo] {
        let rejection = read_manifest_entry(&path).expect_err("must be rejected");
        assert_eq!(rejection.kind, ManifestErrorKind::Unreadable);
    }
}

#[test]
fn manifest_listing_is_capped_with_one_diagnostic() {
    let library = Library::new();
    for index in 0..=MAX_MANIFESTS_PER_LIBRARY {
        fs::write(
            library.steamapps().join(format!("appmanifest_{index}.acf")),
            b"",
        )
        .expect("manifest");
    }
    let mut diagnostics = Vec::new();

    let paths = list_manifest_paths(&library.steamapps(), &mut diagnostics);

    assert_eq!(paths.len(), MAX_MANIFESTS_PER_LIBRARY);
    assert_eq!(diagnostics.len(), 1);
}
