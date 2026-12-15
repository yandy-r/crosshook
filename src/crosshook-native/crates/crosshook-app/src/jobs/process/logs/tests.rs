//! Tests for log-file creation and the log-directory seam.

use std::io::Write;
use std::os::unix::fs::PermissionsExt;

use crosshook_core::runtime_files::{open_private_dir, CandidateRoot, LogDirCandidate};

use super::{describe_log_failure, slugify_target, test_log_dir, unusable_log_dir, LogDir};
use crate::AppErrorKind;

fn mode_of(path: &std::path::Path) -> u32 {
    std::fs::symlink_metadata(path)
        .unwrap()
        .permissions()
        .mode()
        & 0o777
}

#[test]
fn create_log_file_creates_a_named_file_in_the_directory() {
    let root = tempfile::tempdir().unwrap();
    let log_dir = test_log_dir(root.path());
    let dir = log_dir.path().expect("usable log dir");

    let (path, _) = log_dir.create_log_file("game", "quest").expect("log file");

    assert_eq!(path.parent(), Some(dir.as_path()));
    assert!(path.is_file(), "the log file exists and is empty");
    assert!(path
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("game-quest-"));
}

#[test]
fn create_log_file_never_truncates_an_existing_same_millisecond_file() {
    let root = tempfile::tempdir().unwrap();
    let log_dir = test_log_dir(root.path());
    // Two sessions in the same millisecond resolve to the same stem; the
    // second call must not open (and truncate) the first file.
    let (first, _) = log_dir
        .create_log_file("game", "twin")
        .expect("first log file");
    std::fs::write(&first, b"first-session-bytes").unwrap();

    let (second, _) = log_dir
        .create_log_file("game", "twin")
        .expect("second log file");

    assert_ne!(first, second, "the second session gets its own file");
    assert_eq!(
        std::fs::read(&first).unwrap(),
        b"first-session-bytes",
        "the first session's log is never truncated"
    );
    assert!(second.is_file());
}

#[test]
fn create_log_file_is_owner_only_and_writes_through_the_handle() {
    let root = tempfile::tempdir().unwrap();
    let log_dir = test_log_dir(root.path());
    let dir = log_dir.path().unwrap();

    let (path, mut file) = log_dir.create_log_file("run", "tool").expect("log file");

    assert_eq!(path.parent(), Some(dir.as_path()));
    let mode = mode_of(&path);
    assert_eq!(mode, 0o600, "log file mode is {mode:o}");

    // Child stdio is attached to clones of the returned handle.
    let mut clone = file.try_clone().expect("clone handle");
    file.write_all(b"first\n").unwrap();
    clone.write_all(b"second\n").unwrap();
    drop((file, clone));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "first\nsecond\n");
}

#[test]
fn an_unusable_directory_fails_with_a_path_free_io_error() {
    let log_dir = unusable_log_dir();

    let error = log_dir
        .create_log_file("game", "quest")
        .expect_err("no log directory");

    assert_eq!(error.kind(), AppErrorKind::Io);
    assert_eq!(error.message(), "no private log directory available");
}

#[test]
fn a_directory_deleted_after_opening_is_re_resolved_for_every_clone() {
    let root = tempfile::tempdir().unwrap();
    let log_dir = test_log_dir(root.path());
    let other_service = log_dir.clone();
    let dir = log_dir.path().unwrap();
    std::fs::remove_dir_all(&dir).unwrap();

    let (path, _) = log_dir
        .create_log_file("game", "quest")
        .expect("the deleted directory is re-resolved");

    assert_eq!(path.parent(), Some(dir.as_path()));
    assert!(path.is_file());
    assert_eq!(mode_of(&dir), 0o700, "the recreated directory is private");
    // The clone shares the new handle: it creates in the recreated directory
    // without resolving again.
    let (second, _) = other_service.create_log_file("run", "tool").unwrap();
    assert_eq!(second.parent(), Some(dir.as_path()));
}

#[test]
fn a_deleted_directory_that_cannot_be_re_resolved_fails_path_free() {
    let root = tempfile::tempdir().unwrap();
    let candidate = LogDirCandidate {
        root: root.path().to_path_buf(),
        relative: vec!["logs"],
        kind: CandidateRoot::State,
    };
    let log_dir = LogDir::new(open_private_dir(&candidate), || {
        Err(crosshook_core::runtime_files::RuntimeDirError::NoUsableDir)
    });
    std::fs::remove_dir_all(root.path().join("logs")).unwrap();

    let error = log_dir
        .create_log_file("game", "quest")
        .expect_err("re-resolve failed");

    assert_eq!(error.kind(), AppErrorKind::Io);
    assert_eq!(error.message(), "no private log directory available");
}

#[test]
fn a_fixed_directory_is_never_re_resolved() {
    let root = tempfile::tempdir().unwrap();
    let candidate = LogDirCandidate {
        root: root.path().to_path_buf(),
        relative: vec!["logs"],
        kind: CandidateRoot::State,
    };
    let log_dir = LogDir::fixed(open_private_dir(&candidate).unwrap());
    std::fs::remove_dir_all(root.path().join("logs")).unwrap();

    let error = log_dir
        .create_log_file("cli", "quest")
        .expect_err("a fixed directory is not re-resolved");

    assert_eq!(error.kind(), AppErrorKind::Io);
    assert!(!root.path().join("logs").exists(), "nothing was recreated");
}

#[test]
fn slugify_target_lowercases_and_trims_separators() {
    assert_eq!(slugify_target("  My Game: 2!! ", "fallback"), "my-game--2");
    assert_eq!(slugify_target("***", "fallback"), "fallback");
}

#[test]
fn slugify_target_caps_long_names() {
    let slug = slugify_target(&"a".repeat(500), "x");
    assert_eq!(slug.len(), 64);
}

#[test]
fn describe_log_failure_keeps_the_unusable_directory_text_and_labels_the_rest() {
    let unusable = unusable_log_dir()
        .create_log_file("update", "quest")
        .unwrap_err();
    let kept = describe_log_failure(unusable, "update");
    assert_eq!(kept.message(), "no private log directory available");

    let other = crate::AppError::new(AppErrorKind::Io, "log file I/O failed: other");
    let labelled = describe_log_failure(other, "update");
    assert_eq!(labelled.kind(), AppErrorKind::Io);
    assert_eq!(
        labelled.message(),
        "failed to create the update log: log file I/O failed: other"
    );
}
