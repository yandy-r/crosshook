//! Regression tests for the lexical classification in
//! `normalize_flatpak_host_path` (YAN-2706): every spelling of a `/run/host`
//! or document-portal path is classified like its canonical form, and `..`
//! is never stripped through.

use std::cell::RefCell;

use super::super::detect::{normalize_flatpak_host_path, normalize_flatpak_host_path_with};

/// Normalizes `path` with no readable xattr, recording every path the xattr
/// was requested for.
fn normalize_recording(path: &str) -> (String, Vec<String>) {
    let requested = RefCell::new(Vec::new());
    let normalized = normalize_flatpak_host_path_with(path, &|portal_path| {
        requested.borrow_mut().push(portal_path.to_string());
        None
    });
    (normalized, requested.into_inner())
}

#[test]
fn strips_non_canonical_host_mount_spellings() {
    for spelling in [
        "/run/host/usr/bin/game",
        "//run/host/usr/bin/game",
        "/run/./host/usr/bin/game",
        "/run//host//usr/./bin/game",
        "/./run/host/usr/bin/game/",
        "/var/run/host/usr/bin/game",
        "//var/./run/host/usr/bin/game",
        "/run/host/run/host/usr/bin/game",
        "/run/host/var/run/host/usr/bin/game",
        "  /run/host/usr/bin/game  ",
    ] {
        assert_eq!(
            normalize_flatpak_host_path(spelling),
            "/usr/bin/game",
            "for `{spelling}`"
        );
    }
}

#[test]
fn host_mount_root_spellings_become_root() {
    for spelling in [
        "/run/host",
        "/run/host/",
        "//run/host/.",
        "/var/run/host",
        "/run/host/run/host",
    ] {
        assert_eq!(
            normalize_flatpak_host_path(spelling),
            "/",
            "for `{spelling}`"
        );
    }
}

#[test]
fn never_strips_host_mount_through_parent_components() {
    for path in [
        "/run/host/../etc/passwd",
        "/run/host/..",
        "//run/host/../x",
        "/run/./host/../x",
        "/var/run/host/../x",
        "/run/host/home/../../x",
        "/run/host/home/user/../other/game.exe",
        "/run/host/run/host/../x",
    ] {
        let (normalized, requested) = normalize_recording(path);
        assert_eq!(normalized, path, "for `{path}`");
        assert!(requested.is_empty(), "no xattr read for `{path}`");
    }
}

#[test]
fn keeps_parent_components_in_document_portal_paths() {
    for path in [
        "/run/flatpak/doc/abc/../x",
        "/run/user/1000/doc/abc/Games/../game.exe",
        "/home/../run/flatpak/doc/abc/game.exe",
        "/run/host/run/flatpak/doc/../abc/game.exe",
    ] {
        let (normalized, requested) = normalize_recording(path);
        assert_eq!(normalized, path, "for `{path}`");
        assert!(requested.is_empty(), "no xattr read for `{path}`");
    }
}

#[test]
fn reads_xattr_of_canonical_document_portal_path() {
    for (spelling, canonical) in [
        (
            "/run/flatpak/doc/abc/game.exe",
            "/run/flatpak/doc/abc/game.exe",
        ),
        (
            "//run/flatpak/doc/abc/game.exe",
            "/run/flatpak/doc/abc/game.exe",
        ),
        (
            "/run/./flatpak//doc/abc/./game.exe",
            "/run/flatpak/doc/abc/game.exe",
        ),
        (
            "/var/run/user/1000/doc/abc/game.exe",
            "/run/user/1000/doc/abc/game.exe",
        ),
        (
            "/run/host/run/user/1000/doc/abc/game.exe",
            "/run/user/1000/doc/abc/game.exe",
        ),
        (
            "/var/run/host/var/run/flatpak/doc/abc/game.exe/",
            "/run/flatpak/doc/abc/game.exe",
        ),
    ] {
        let requested = RefCell::new(Vec::new());
        let normalized = normalize_flatpak_host_path_with(spelling, &|portal_path| {
            requested.borrow_mut().push(portal_path.to_string());
            Some(b"/home/user/Games/game.exe".to_vec())
        });
        assert_eq!(normalized, "/home/user/Games/game.exe", "for `{spelling}`");
        assert_eq!(
            requested.into_inner(),
            vec![canonical.to_string()],
            "for `{spelling}`"
        );
    }
}

#[test]
fn applies_nested_entry_rule_to_non_canonical_portal_paths() {
    let normalized =
        normalize_flatpak_host_path_with("//run/flatpak/doc/abc/Games/./sub/game.exe", &|_| {
            Some(b"/home/user/Games".to_vec())
        });
    assert_eq!(normalized, "/home/user/Games/sub/game.exe");
}

#[test]
fn unreadable_portal_paths_keep_their_previous_result() {
    // Without a `/run/host` prefix the path is returned trimmed, as before.
    for path in [
        "/run/flatpak/doc/abc/game.exe",
        "//run/flatpak/doc/abc/game.exe",
        "/var/run/user/1000/doc/abc/game.exe",
    ] {
        let (normalized, requested) = normalize_recording(&format!(" {path} "));
        assert_eq!(normalized, path, "for `{path}`");
        assert_eq!(requested.len(), 1, "one xattr read for `{path}`");
    }
    // With a `/run/host` prefix the prefix is still stripped, as before.
    let (normalized, _) = normalize_recording("/run/host/run/flatpak/doc/abc/game.exe");
    assert_eq!(normalized, "/run/flatpak/doc/abc/game.exe");
}

#[test]
fn leaves_other_paths_unchanged() {
    for path in [
        "/run/hostess/usr/bin/game",
        "/home/run/host/usr/bin/game",
        "/var/run/hostx/game",
        "/run/user/me/doc/abc/game.exe",
        "/run/user/1000/docs/abc/game.exe",
        "/home/user/run/flatpak/doc/abc/game.exe",
        "//home//user/./Games/game.exe",
        "/home/user/../other/game.exe",
        "/",
        r"C:\Games\game.exe",
        "Z:/Games/game.exe",
        "relative/run/host/game",
        "run/host/game",
    ] {
        let (normalized, requested) = normalize_recording(path);
        assert_eq!(normalized, path, "for `{path}`");
        assert!(requested.is_empty(), "no xattr read for `{path}`");
    }
    assert_eq!(normalize_flatpak_host_path("   "), "");
}

#[test]
fn normalization_is_idempotent() {
    for path in [
        "//run/host/usr/bin/game",
        "/var/run/host/run/host/home/user/game.exe",
        "/run/host/../x",
        "/run/host",
        "/run/host/run/flatpak/doc/abc/game.exe",
        "//home//user/game.exe",
    ] {
        let once = normalize_flatpak_host_path(path);
        assert_eq!(normalize_flatpak_host_path(&once), once, "for `{path}`");
    }
}

#[test]
fn untrusted_xattr_values_count_as_unreadable() {
    for value in [
        "",
        "relative/game.exe",
        "/home/user/Games/../../etc/game.exe",
        "/run/flatpak/doc/other/game.exe",
        "//run/user/1000/doc/other/game.exe",
        "/run/host/run/flatpak/doc/other/game.exe",
        "/home/user/game\0.exe",
    ] {
        let read = |_: &str| Some(value.as_bytes().to_vec());
        assert_eq!(
            normalize_flatpak_host_path_with("/run/flatpak/doc/abc/game.exe", &read),
            "/run/flatpak/doc/abc/game.exe",
            "for xattr {value:?}"
        );
        assert_eq!(
            normalize_flatpak_host_path_with("/run/host/run/flatpak/doc/abc/game.exe", &read),
            "/run/flatpak/doc/abc/game.exe",
            "for xattr {value:?} under /run/host"
        );
    }
}

#[test]
fn trims_surrounding_whitespace_before_classifying() {
    assert_eq!(
        normalize_flatpak_host_path("\t//run/host/usr/bin/game\n"),
        "/usr/bin/game"
    );
    assert_eq!(
        normalize_flatpak_host_path(" /home/user/Games/ "),
        "/home/user/Games/"
    );
}

#[test]
fn unreadable_portal_results_are_stable() {
    for path in [
        "/var/run/host/var/run/flatpak/doc/abc/game.exe",
        "//run/host/run/user/1000/doc/abc/game.exe/",
    ] {
        let (once, _) = normalize_recording(path);
        let (twice, _) = normalize_recording(&once);
        assert_eq!(twice, once, "for `{path}`");
    }
}

/// YAN-2716: the xattr value is decoded strictly, like the picked-path
/// resolver: one trailing NUL is stripped, nothing is trimmed.
#[test]
fn xattr_values_are_decoded_strictly() {
    for (raw, expected) in [
        (&b"/home/user/game.exe\0"[..], "/home/user/game.exe"),
        (b"/home/user/game.exe ", "/home/user/game.exe "),
        (b"/home/user/ game.exe\n\0", "/home/user/ game.exe\n"),
    ] {
        assert_eq!(
            normalize_flatpak_host_path_with("/run/flatpak/doc/abc/game.exe", &|_| Some(
                raw.to_vec()
            )),
            expected,
            "for xattr {raw:?}"
        );
    }
}

/// YAN-2716: a value that is not strictly decodable counts as unreadable, so
/// the documented fallback applies instead of a guessed path.
#[test]
fn undecodable_xattr_values_count_as_unreadable() {
    for raw in [
        &b"/home/user/game\xff.exe"[..],
        b"/home/user/game.exe\0\0",
        b"/home/user/ga\0me.exe",
        b" /home/user/game.exe",
        b"\0",
    ] {
        let read = |_: &str| Some(raw.to_vec());
        assert_eq!(
            normalize_flatpak_host_path_with("/run/flatpak/doc/abc/game.exe", &read),
            "/run/flatpak/doc/abc/game.exe",
            "for xattr {raw:?}"
        );
        assert_eq!(
            normalize_flatpak_host_path_with("/run/host/run/flatpak/doc/abc/game.exe", &read),
            "/run/flatpak/doc/abc/game.exe",
            "for xattr {raw:?} under /run/host"
        );
    }
}
