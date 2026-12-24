//! Tests for launcher path derivation: any launcher name resolves to a file
//! directly inside the two fixed launcher directories (YAN-1582).

use std::path::{Component, Path};

use super::super::paths::{derive_launcher_paths_from_slug, launcher_file_paths};

const HOME: &str = "/home/user";

const ADVERSARIAL_NAMES: [&str; 14] = [
    "../../evil",
    "..",
    ".",
    "/etc/passwd",
    "a/b",
    "a\\b",
    "..\\..\\evil",
    "/run/host/etc/passwd",
    "a\0b",
    "a\nb",
    "%2e%2e%2fevil",
    "\u{1F3AE}\u{1F525}",
    "",
    "   ",
];

/// Asserts both files sit directly in their fixed directory, under a plain name.
fn assert_confined(name: &str, (script, desktop_entry): (String, String)) {
    for (path, directory) in [
        (&script, ".local/share/crosshook/launchers"),
        (&desktop_entry, ".local/share/applications"),
    ] {
        let relative = Path::new(path)
            .strip_prefix(Path::new(HOME).join(directory))
            .unwrap_or_else(|_| panic!("{name:?} resolved outside {directory}: {path}"));
        let components: Vec<_> = relative.components().collect();
        assert!(
            matches!(components.as_slice(), [Component::Normal(_)]),
            "{name:?} resolved to {path}"
        );
    }
}

#[test]
fn adversarial_names_resolve_inside_the_launcher_directories() {
    for name in ADVERSARIAL_NAMES {
        assert_confined(
            name,
            launcher_file_paths(name, "12345", "/trainers/test.exe", HOME, ""),
        );
        assert_confined(name, derive_launcher_paths_from_slug(name, HOME, ""));
        // An empty launcher name falls back to the App ID, then the fixed slug.
        assert_confined(name, launcher_file_paths("", name, "", HOME, ""));
        // ... or to the trainer file stem.
        assert_confined(name, launcher_file_paths("", "", name, HOME, ""));
    }
}

#[test]
fn names_without_alphanumerics_use_the_fallback_slug() {
    for name in ["\u{1F3AE}\u{1F525}", "..", "///"] {
        let (script, _) = launcher_file_paths(name, "", "", HOME, "");
        assert_eq!(
            script,
            "/home/user/.local/share/crosshook/launchers/crosshook-trainer-trainer.sh"
        );
    }
}
