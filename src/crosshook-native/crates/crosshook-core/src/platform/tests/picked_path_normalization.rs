//! Picked paths are classified after lexical cleanup: a spelling with extra
//! separators, `.` or `..` components, or a `/run/host` or `/var/run` prefix
//! gets the same document-portal and `/run/host` rules as its canonical form.

use std::path::PathBuf;

use super::super::picked_path::resolve_picked_host_path;
use super::super::{resolve_picked_host_path_default, resolve_picked_sandbox_path, HostPathError};
use super::picked_path::{
    invalid_reply, resolve_without_portal, unresolved, FakePortal, FakeXattr, DOC_FILE,
    FLATPAK_DOC_FILE,
};

fn parent_component(file_name: &str) -> HostPathError {
    HostPathError::ParentDirectoryComponent {
        file_name: file_name.to_string(),
    }
}

/// Non-canonical spellings of a document-portal path resolve exactly like the
/// canonical one: the xattr is read from the canonical path, never returned
/// as a host path unchanged.
#[tokio::test]
async fn non_canonical_portal_spellings_resolve_through_the_portal() {
    for (input, canonical) in [
        ("//run/user/1000/doc/abc123/game.exe", DOC_FILE),
        ("/run//user///1000/doc/abc123//game.exe", DOC_FILE),
        ("/run/./user/1000/doc/abc123/game.exe", DOC_FILE),
        ("/./run/user/1000/./doc/./abc123/game.exe/.", DOC_FILE),
        ("/run/user/1000/doc/abc123/game.exe/", DOC_FILE),
        ("//run/flatpak//doc/abc123/game.exe", FLATPAK_DOC_FILE),
        ("/run/host/run/user/1000/doc/abc123/game.exe", DOC_FILE),
        ("/run/host//run/user/1000/doc/abc123/game.exe", DOC_FILE),
        (
            "//run/./host//run/flatpak/doc/abc123/game.exe",
            FLATPAK_DOC_FILE,
        ),
        ("/var/run/user/1000/doc/abc123/game.exe", DOC_FILE),
        (
            "/run/host/var/run/flatpak/doc/abc123/game.exe",
            FLATPAK_DOC_FILE,
        ),
        ("/var/run/host/run/user/1000/doc/abc123/game.exe", DOC_FILE),
        (
            "/var/run/host/var/run/user/1000/doc/abc123/game.exe",
            DOC_FILE,
        ),
    ] {
        let xattr = FakeXattr::returning(Some(b"/home/user/Games/game.exe"));
        let portal = FakePortal::replying(&[("abc123", b"/wrong/path")]);

        let resolved = resolve_picked_host_path(input, &xattr, &portal).await;

        assert_eq!(
            resolved,
            Ok(PathBuf::from("/home/user/Games/game.exe")),
            "for `{input}`"
        );
        assert_eq!(xattr.calls(), vec![canonical.to_string()], "for `{input}`");
        assert!(portal.calls().is_empty(), "portal called for `{input}`");
    }
}

#[tokio::test]
async fn non_canonical_portal_spelling_falls_back_to_dbus() {
    let portal = FakePortal::replying(&[("abc123", b"/home/user/Games\0")]);

    let resolved = resolve_picked_host_path(
        "/run/host//run/./user/1000/doc/abc123/Games/./sub//game.exe",
        &FakeXattr::returning(None),
        &portal,
    )
    .await;

    assert_eq!(resolved, Ok(PathBuf::from("/home/user/Games/sub/game.exe")));
    assert_eq!(portal.calls(), vec![vec!["abc123".to_string()]]);
}

/// `..` cannot be resolved lexically without trusting that no earlier
/// component is a symlink, so a host pick containing one is rejected.
#[tokio::test]
async fn parent_components_are_rejected_before_any_io() {
    for (input, file_name) in [
        ("/home/../run/flatpak/doc/abc123/x.exe", "x.exe"),
        ("/home/user/../../run/user/1000/doc/abc123/x.exe", "x.exe"),
        ("/home/user/../other/game.exe", "game.exe"),
        ("/run/host/../run/user/1000/doc/abc123/x.exe", "x.exe"),
        ("/run/host/..", "host"),
        ("/run/host/usr/../etc/passwd", "passwd"),
        ("/..", "/"),
        ("/var/home/user/Games/..", "Games"),
    ] {
        assert_eq!(
            resolve_without_portal(input).await,
            Err(parent_component(file_name)),
            "for `{input}`"
        );
    }
}

/// `..` below a document-portal mount keeps its existing, more specific
/// rejection, whatever the spelling of the mount.
#[tokio::test]
async fn parent_components_inside_portal_mounts_are_unresolved() {
    for (input, file_name) in [
        ("/run/flatpak/doc/abc123/a/../../x", "x"),
        ("//run/user/1000/doc/abc123/../x.exe", "x.exe"),
        (
            "/run/host/run/flatpak/doc/abc123/Games/../../etc/passwd",
            "passwd",
        ),
        ("/var/run/user/1000/doc/../game.exe", "game.exe"),
    ] {
        assert_eq!(
            resolve_without_portal(input).await,
            Err(unresolved(file_name)),
            "for `{input}`"
        );
    }
}

#[tokio::test]
async fn malformed_non_canonical_portal_paths_are_unresolved() {
    for (input, file_name) in [
        ("//run/user/1000/doc", "doc"),
        ("/run/./flatpak/doc/abc123/.", "abc123"),
        ("/run/host/run/user/1000/doc/abc123", "abc123"),
        ("/var/run/flatpak/doc//", "doc"),
    ] {
        assert_eq!(
            resolve_without_portal(input).await,
            Err(unresolved(file_name)),
            "for `{input}`"
        );
    }
}

#[tokio::test]
async fn run_host_is_stripped_after_cleanup() {
    for (input, expected) in [
        ("//run/host/usr/bin/protontricks", "/usr/bin/protontricks"),
        ("/run/./host/usr/bin/protontricks", "/usr/bin/protontricks"),
        ("/run//host", "/"),
        ("/run/host/.", "/"),
        ("/run/host/run/host/x", "/x"),
        (
            "/var/run/host/usr/bin/protontricks",
            "/usr/bin/protontricks",
        ),
        ("/run/host/var/run/host//x", "/x"),
        ("/run/host/var/run/x", "/var/run/x"),
        (
            "/run/host/var/home/user/game.exe",
            "/var/home/user/game.exe",
        ),
    ] {
        assert_eq!(
            resolve_without_portal(input).await,
            Ok(PathBuf::from(expected)),
            "for `{input}`"
        );
    }
}

/// Paths that only resemble a portal or `/run/host` mount, including
/// symlink-style aliases that are not mount aliases, stay plain host paths.
#[tokio::test]
async fn lookalikes_and_ordinary_aliases_stay_host_paths() {
    for (input, expected) in [
        ("/var/home/user/game.exe", "/var/home/user/game.exe"),
        ("/home/user/game.exe", "/home/user/game.exe"),
        ("/var//home/./user/game.exe", "/var/home/user/game.exe"),
        (
            "/run/user/1000/doc./abc123/x",
            "/run/user/1000/doc./abc123/x",
        ),
        (
            "/run/user/1000/doc-link/abc123/x",
            "/run/user/1000/doc-link/abc123/x",
        ),
        ("/run/hosts/x", "/run/hosts/x"),
        (
            "/home/run/flatpak/doc/abc123/x",
            "/home/run/flatpak/doc/abc123/x",
        ),
        (
            "/var/runner/user/1000/doc/abc123/x",
            "/var/runner/user/1000/doc/abc123/x",
        ),
        ("/run/.../x", "/run/.../x"),
        ("/home/user/game.exe.", "/home/user/game.exe."),
    ] {
        assert_eq!(
            resolve_without_portal(input).await,
            Ok(PathBuf::from(expected)),
            "for `{input}`"
        );
    }
}

#[tokio::test]
async fn default_resolver_rejects_parent_components_before_any_io() {
    assert_eq!(
        resolve_picked_host_path_default("/home/../run/flatpak/doc/abc123/x.exe").await,
        Err(parent_component("x.exe"))
    );
    assert_eq!(
        resolve_picked_host_path_default(" //run/./host//usr/bin/x ").await,
        Ok(PathBuf::from("/usr/bin/x"))
    );
}

#[test]
fn parent_component_error_names_the_file_not_the_path() {
    let message = parent_component("x.exe").to_string();
    assert!(message.contains("\"x.exe\""), "message: {message}");
    assert!(message.contains(".."), "message: {message}");
    assert!(!message.contains("/run/"), "message leaks path: {message}");
}

#[test]
fn sandbox_resolution_classifies_after_cleanup() {
    for (input, expected) in [
        ("//run/user/1000/doc/abc123/game.exe", DOC_FILE),
        ("/run/./flatpak/doc/abc123/game.exe/.", FLATPAK_DOC_FILE),
        ("/run/host//run/user/1000/doc/abc123/game.exe", DOC_FILE),
        ("/var/run/user/1000/doc/abc123/game.exe", DOC_FILE),
        ("//run/host//home/user/art.png", "/home/user/art.png"),
        ("/run//host", "/"),
        ("/var/home//user/art.png", "/var/home/user/art.png"),
        (" C:\\Games\\art.png ", "C:\\Games\\art.png"),
        ("art/./x.png", "art/./x.png"),
        ("", ""),
    ] {
        assert_eq!(
            resolve_picked_sandbox_path(input),
            expected,
            "for `{input}`"
        );
    }
}

/// Sandbox picks are read by CrossHook itself, where the kernel resolves `..`
/// inside the sandbox, so they keep `..` and never turn into host paths.
#[test]
fn sandbox_resolution_keeps_parent_components() {
    for (input, expected) in [
        (
            "/home/../run/flatpak/doc/abc123/x.exe",
            "/home/../run/flatpak/doc/abc123/x.exe",
        ),
        (
            "/run/user/1000/doc/abc123/../x",
            "/run/user/1000/doc/abc123/../x",
        ),
        ("/run/host/../x", "/run/host/../x"),
    ] {
        assert_eq!(
            resolve_picked_sandbox_path(input),
            expected,
            "for `{input}`"
        );
    }
}

#[tokio::test]
async fn nul_characters_are_rejected_before_any_io() {
    for input in [
        "/run/user/1000/doc\0/x",
        "/run/user/1000/doc/ab\0c/x.exe",
        "/home/user/game\0.exe",
        "C:\\Games\0\\game.exe",
    ] {
        assert_eq!(
            resolve_without_portal(input).await,
            Err(HostPathError::ContainsNul),
            "for `{input:?}`"
        );
    }
}

/// A portal answer that still names a portal location or keeps `..` is not
/// trusted: a bad xattr falls back to D-Bus, a bad D-Bus reply is an error.
#[tokio::test]
async fn sandbox_only_portal_replies_are_not_trusted() {
    let unusable: [&[u8]; 5] = [
        b"/run/user/1000/doc/other/game.exe",
        b"/run/flatpak/doc/other/game.exe",
        b"/run/host/run/user/1000/doc/other/game.exe",
        b"//var/run/user/1000/doc/other/game.exe",
        b"/home/user/../game.exe",
    ];
    for value in unusable {
        let xattr = FakeXattr::returning(Some(value));
        let portal = FakePortal::replying(&[("abc123", b"/home/user/game.exe")]);
        assert_eq!(
            resolve_picked_host_path(DOC_FILE, &xattr, &portal).await,
            Ok(PathBuf::from("/home/user/game.exe")),
            "xattr {value:?}"
        );
        assert_eq!(portal.calls().len(), 1, "xattr {value:?}");

        let portal = FakePortal::replying(&[("abc123", value)]);
        assert_eq!(
            resolve_picked_host_path(DOC_FILE, &FakeXattr::returning(None), &portal).await,
            Err(invalid_reply("game.exe")),
            "reply {value:?}"
        );
    }
}

/// Resolving a resolved host path again changes nothing.
#[tokio::test]
async fn host_resolution_is_idempotent() {
    for input in [
        "/run/host/run/host/x",
        "//run/./host//usr/bin/x",
        "/var/run/host/home/user/game.exe",
        "/home//user/./game.exe/",
    ] {
        let once = resolve_without_portal(input).await.unwrap();
        let twice = resolve_without_portal(once.to_str().unwrap()).await;
        assert_eq!(twice, Ok(once), "for `{input}`");
    }
}
