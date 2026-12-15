//! Tests for the `host_env` module.

use std::fs;
use std::io::Write;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::PathBuf;

use super::super::host_env::{
    create_host_env_file_in, host_env_dir_candidates, HOST_ENV_FILE_PREFIX, HOST_ENV_FILE_SUFFIX,
};
use super::super::location::RuntimeDirInputs;
use super::super::{
    open_private_dir, CandidateRoot, LogDirCandidate, RuntimeDirError, FLATPAK_APP_ID,
};

fn inputs(flatpak: bool, runtime_dir: Option<&str>) -> RuntimeDirInputs {
    RuntimeDirInputs {
        runtime_dir: runtime_dir.map(PathBuf::from),
        state_dir: Some(PathBuf::from("/home/u/.local/state")),
        flatpak,
    }
}

fn paths(candidates: &[LogDirCandidate]) -> Vec<PathBuf> {
    candidates.iter().map(LogDirCandidate::path).collect()
}

#[test]
fn flatpak_prefers_the_host_visible_runtime_dir_then_the_cache_home() {
    let candidates = host_env_dir_candidates(
        &inputs(true, Some("/run/user/1000")),
        Some(PathBuf::from("/home/u/.var/app/x/cache")),
    );
    assert_eq!(
        paths(&candidates),
        vec![
            PathBuf::from(format!("/run/user/1000/app/{FLATPAK_APP_ID}/crosshook")),
            PathBuf::from("/home/u/.var/app/x/cache/crosshook"),
        ]
    );
    assert_eq!(candidates[0].kind, CandidateRoot::Runtime);
    assert_eq!(candidates[1].kind, CandidateRoot::State);
}

#[test]
fn never_falls_back_to_tmp_or_a_relative_dir() {
    assert!(host_env_dir_candidates(&inputs(true, None), None).is_empty());
    assert!(host_env_dir_candidates(
        &inputs(true, Some("run/user")),
        Some(PathBuf::from("cache"))
    )
    .is_empty());
    let candidates = host_env_dir_candidates(
        &inputs(true, Some("/run/user/1000")),
        Some(PathBuf::from("/home/u/.cache")),
    );
    let tmp = std::env::temp_dir();
    assert!(paths(&candidates)
        .iter()
        .all(|path| !path.starts_with("/tmp") && !path.starts_with(&tmp)));
}

#[test]
fn creates_a_fresh_0600_file_directly_in_the_private_dir() {
    let root = tempfile::tempdir().unwrap();
    let dir = open_private_dir(&LogDirCandidate {
        root: root.path().to_path_buf(),
        relative: vec!["crosshook"],
        kind: CandidateRoot::State,
    })
    .unwrap();
    let dir_mode = fs::metadata(dir.path()).unwrap().permissions().mode() & 0o777;
    assert_eq!(dir_mode, 0o700);

    let (first, mut file) = create_host_env_file_in(&dir).unwrap();
    file.write_all(b"KEY='value'\n").unwrap();
    let (second, _) = create_host_env_file_in(&dir).unwrap();

    assert_ne!(first, second);
    for path in [&first, &second] {
        assert_eq!(path.parent(), Some(dir.path()));
        let name = path.file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with(HOST_ENV_FILE_PREFIX) && name.ends_with(HOST_ENV_FILE_SUFFIX));
        let metadata = fs::symlink_metadata(path).unwrap();
        assert!(metadata.is_file());
        assert_eq!(metadata.permissions().mode() & 0o777, 0o600);
    }
    assert_eq!(fs::read_to_string(&first).unwrap(), "KEY='value'\n");
}

#[test]
fn a_symlinked_env_dir_is_refused() {
    let root = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    symlink(elsewhere.path(), root.path().join("crosshook")).unwrap();
    let result = open_private_dir(&LogDirCandidate {
        root: root.path().to_path_buf(),
        relative: vec!["crosshook"],
        kind: CandidateRoot::State,
    });
    assert!(matches!(result, Err(RuntimeDirError::NotADirectory)));
}
