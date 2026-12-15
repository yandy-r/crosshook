//! Tests for the private default location of the diagnostic bundle.

use std::fs;
use std::io::Write as _;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};

use tempfile::{tempdir, TempDir};

use super::*;
use crate::runtime_files::{
    diagnostics_dir_candidate, open_private_dir, RuntimeDirInputs, DIAGNOSTICS_SUBDIR,
};

/// Stores rooted in `temp` and options without an explicit output directory.
fn stores(temp: &TempDir) -> (ProfileStore, SettingsStore, DiagnosticBundleOptions) {
    let settings_dir = temp.path().join("settings");
    fs::create_dir_all(&settings_dir).unwrap();
    (
        ProfileStore::with_base_path(temp.path().join("profiles")),
        SettingsStore::with_base_path(settings_dir),
        DiagnosticBundleOptions::default(),
    )
}

fn state_inputs(state: &Path) -> RuntimeDirInputs {
    RuntimeDirInputs {
        runtime_dir: None,
        state_dir: Some(state.to_path_buf()),
        flatpak: false,
    }
}

/// Exports with the default directory under `state` (`$XDG_STATE_HOME`).
fn export_into_state(
    temp: &TempDir,
    state: &Path,
) -> Result<DiagnosticBundleResult, DiagnosticBundleError> {
    let (profiles, settings, options) = stores(temp);
    let candidate = diagnostics_dir_candidate(&state_inputs(state)).unwrap();
    export_diagnostic_bundle_in(&profiles, &settings, &options, || {
        open_private_dir(&candidate)
    })
}

fn mode(path: &Path) -> u32 {
    fs::symlink_metadata(path).unwrap().permissions().mode() & 0o7777
}

#[test]
fn candidate_is_crosshook_diagnostics_under_the_state_dir() {
    let candidate =
        diagnostics_dir_candidate(&state_inputs(Path::new("/home/u/.local/state"))).unwrap();
    assert_eq!(
        candidate.path(),
        PathBuf::from("/home/u/.local/state/crosshook").join(DIAGNOSTICS_SUBDIR)
    );
    assert!(diagnostics_dir_candidate(&RuntimeDirInputs {
        runtime_dir: Some(PathBuf::from("/run/user/1000")),
        state_dir: Some(PathBuf::from("relative/state")),
        flatpak: false,
    })
    .is_none());
}

#[test]
fn default_export_is_a_new_0600_file_with_a_random_name_in_a_0700_dir() {
    let temp = tempdir().unwrap();
    let state = temp.path().join("state");

    let first = export_into_state(&temp, &state).unwrap();
    let second = export_into_state(&temp, &state).unwrap();

    let dir = state.join("crosshook").join(DIAGNOSTICS_SUBDIR);
    assert_eq!(mode(&dir), 0o700);
    for result in [&first, &second] {
        let path = Path::new(&result.archive_path);
        assert_eq!(path.parent(), Some(dir.as_path()));
        assert_eq!(mode(path), 0o600);
        let name = path.file_name().unwrap().to_str().unwrap();
        let suffix = name
            .strip_prefix("crosshook-diagnostics-")
            .and_then(|rest| rest.strip_suffix(".tar.gz"))
            .unwrap();
        let random = suffix.rsplit('-').next().unwrap();
        assert_eq!(random.len(), 16, "{name}");
        assert!(random.chars().all(|c| c.is_ascii_hexdigit()), "{name}");
        assert!(tests::read_entries(&result.archive_path)
            .iter()
            .any(|(entry, _)| entry.ends_with("system-info.txt")));
    }
    assert_ne!(first.archive_path, second.archive_path);
}

#[test]
fn planted_symlink_and_file_at_the_predictable_name_are_left_alone() {
    let temp = tempdir().unwrap();
    let state = temp.path().join("state");
    let dir = state.join("crosshook").join(DIAGNOSTICS_SUBDIR);
    fs::create_dir_all(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    let victim = temp.path().join("victim.txt");
    fs::write(&victim, b"keep").unwrap();
    let prefix = bundle_prefix();
    symlink(&victim, dir.join(format!("{prefix}.tar.gz"))).unwrap();
    let existing = dir.join(format!("{prefix}-existing.tar.gz"));
    fs::File::create(&existing)
        .unwrap()
        .write_all(b"old")
        .unwrap();

    let result = export_into_state(&temp, &state).unwrap();

    assert_eq!(fs::read(&victim).unwrap(), b"keep");
    assert_eq!(fs::read(&existing).unwrap(), b"old");
    assert_ne!(
        Path::new(&result.archive_path),
        dir.join(format!("{prefix}.tar.gz"))
    );
}

#[test]
fn a_symlinked_diagnostics_dir_is_refused_and_nothing_is_written() {
    let temp = tempdir().unwrap();
    let state = temp.path().join("state");
    fs::create_dir_all(state.join("crosshook")).unwrap();
    let elsewhere = temp.path().join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    symlink(&elsewhere, state.join("crosshook").join(DIAGNOSTICS_SUBDIR)).unwrap();

    let error = export_into_state(&temp, &state).unwrap_err();

    assert!(
        matches!(error, DiagnosticBundleError::PrivateDir(_)),
        "{error:?}"
    );
    assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);
}

#[test]
fn an_explicit_output_dir_is_used_as_before() {
    let temp = tempdir().unwrap();
    let (profiles, settings, mut options) = stores(&temp);
    let output = temp.path().join("chosen").join("nested");
    options.output_dir = Some(output.clone());

    let result = export_diagnostic_bundle_in(&profiles, &settings, &options, || {
        panic!("the private default directory must not be opened")
    })
    .unwrap();

    let path = Path::new(&result.archive_path);
    assert_eq!(path.parent(), Some(output.as_path()));
    let name = path.file_name().unwrap().to_str().unwrap();
    assert!(name.starts_with("crosshook-diagnostics-") && name.ends_with(".tar.gz"));
    assert!(
        !name.trim_end_matches(".tar.gz")["crosshook-diagnostics-".len()..]
            .contains(|c: char| c.is_ascii_alphabetic())
    );
}

#[test]
fn private_dir_error_display_has_no_path() {
    let error = DiagnosticBundleError::PrivateDir(RuntimeDirError::Io(io::Error::new(
        io::ErrorKind::PermissionDenied,
        "/home/someone/.local/state",
    )));
    let text = error.to_string();
    assert!(!text.contains("/home"), "{text}");
    assert!(text.contains("private directory"), "{text}");
}
