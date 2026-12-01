//! Tests for crash log writing, the cap, the marker and redaction.

use std::os::unix::fs::PermissionsExt;

use chrono::{Duration, TimeZone, Utc};
use tempfile::tempdir;

use super::*;

fn at(seconds: i64) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 1, 4, 0, 0).unwrap() + Duration::seconds(seconds)
}

#[test]
fn crash_write_creates_a_private_log_and_the_marker() {
    let temp = tempdir().unwrap();
    let dir = CrashLogDir::at(temp.path().join("logs").join(CRASH_DIR_NAME));
    let path = dir.write("report body", at(0)).unwrap();

    assert_eq!(
        path.file_name().unwrap().to_str().unwrap(),
        "crash-20261201T040000.000Z.log"
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), "report body");
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&path), 0o600);
    assert_eq!(mode(dir.path()), 0o700);
    assert_eq!(
        fs::read_to_string(dir.path().join(MARKER_FILE_NAME)).unwrap(),
        "crash-20261201T040000.000Z.log"
    );
}

#[test]
fn crash_write_in_the_same_millisecond_gets_a_new_name() {
    let temp = tempdir().unwrap();
    let dir = CrashLogDir::at(temp.path());
    let first = dir.write("one", at(0)).unwrap();
    let second = dir.write("two", at(0)).unwrap();
    assert_ne!(first, second);
    assert!(second.ends_with("crash-20261201T040000.000Z-1.log"));
    assert_eq!(dir.pending().unwrap().report.as_deref(), Some("two"));
}

#[test]
fn crash_cap_keeps_the_ten_newest_logs() {
    let temp = tempdir().unwrap();
    let dir = CrashLogDir::at(temp.path());
    fs::write(temp.path().join("notes.txt"), "not a crash log").unwrap();
    let written: Vec<PathBuf> = (0..15)
        .map(|second| dir.write(&format!("crash {second}"), at(second)).unwrap())
        .collect();

    let kept = dir.logs();
    assert_eq!(kept.len(), MAX_CRASH_LOGS);
    // Newest first, and exactly the last ten written.
    let expected: Vec<PathBuf> = written.iter().rev().take(MAX_CRASH_LOGS).cloned().collect();
    assert_eq!(kept, expected);
    for old in &written[..5] {
        assert!(!old.exists(), "{old:?} should be pruned");
    }
    // Foreign files are never touched.
    assert!(temp.path().join("notes.txt").exists());
}

#[test]
fn crash_marker_round_trip_and_dismiss() {
    let temp = tempdir().unwrap();
    let dir = CrashLogDir::at(temp.path());
    assert_eq!(dir.pending(), None);

    let path = dir.write("boom", at(1)).unwrap();
    let pending = dir.pending().unwrap();
    assert_eq!(pending.log_path, path);
    assert_eq!(pending.report.as_deref(), Some("boom"));

    dir.acknowledge(&path).unwrap();
    assert_eq!(dir.pending(), None);
    // The log stays; only the marker goes.
    assert!(path.exists());
    // Dismissing twice is fine.
    dir.acknowledge(&path).unwrap();
}

#[test]
fn crash_dismiss_keeps_a_newer_crash_notice() {
    let temp = tempdir().unwrap();
    let dir = CrashLogDir::at(temp.path());
    let shown = dir.write("old", at(1)).unwrap();
    let newer = dir.write("new", at(2)).unwrap();
    dir.acknowledge(&shown).unwrap();
    assert_eq!(dir.pending().unwrap().log_path, newer);
}

#[test]
fn crash_write_keeps_the_new_log_when_the_clock_went_back() {
    let temp = tempdir().unwrap();
    let dir = CrashLogDir::at(temp.path());
    for second in 100..110 {
        dir.write("later", at(second)).unwrap();
    }
    let earlier = dir.write("after a clock step", at(0)).unwrap();
    assert!(earlier.exists());
    assert_eq!(dir.logs().len(), MAX_CRASH_LOGS);
    assert_eq!(dir.pending().unwrap().log_path, earlier);
}

#[test]
fn crash_logs_sort_same_millisecond_names_newest_first() {
    let temp = tempdir().unwrap();
    let dir = CrashLogDir::at(temp.path());
    let first = dir.write("one", at(0)).unwrap();
    let second = dir.write("two", at(0)).unwrap();
    assert_eq!(dir.logs(), [second, first]);
}

#[test]
fn crash_marker_is_replaced_without_temp_leftovers() {
    let temp = tempdir().unwrap();
    let dir = CrashLogDir::at(temp.path());
    dir.write("one", at(0)).unwrap();
    let second = dir.write("two", at(1)).unwrap();
    assert_eq!(dir.pending().unwrap().log_path, second);
    let names: Vec<String> = fs::read_dir(temp.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    assert!(names.iter().all(|name| !name.starts_with('.')), "{names:?}");
}

#[test]
fn crash_marker_fifo_does_not_hang() {
    let temp = tempdir().unwrap();
    let dir = CrashLogDir::at(temp.path());
    nix::unistd::mkfifo(
        &temp.path().join(MARKER_FILE_NAME),
        nix::sys::stat::Mode::S_IRWXU,
    )
    .unwrap();
    assert_eq!(dir.pending(), None);
}

#[test]
fn crash_marker_survives_a_deleted_log() {
    let temp = tempdir().unwrap();
    let dir = CrashLogDir::at(temp.path());
    let path = dir.write("boom", at(1)).unwrap();
    fs::remove_file(&path).unwrap();
    let pending = dir.pending().unwrap();
    assert_eq!(pending.report, None);
}

#[test]
fn crash_marker_naming_a_foreign_file_is_ignored() {
    let temp = tempdir().unwrap();
    let dir = CrashLogDir::at(temp.path());
    fs::write(temp.path().join(MARKER_FILE_NAME), "../settings.toml").unwrap();
    assert_eq!(dir.pending(), None);
}

#[test]
fn crash_reads_refuse_symlinks() {
    let temp = tempdir().unwrap();
    let dir = CrashLogDir::at(temp.path());
    let outside = temp.path().join("secret.txt");
    fs::write(&outside, "secret").unwrap();
    std::os::unix::fs::symlink(&outside, temp.path().join("crash-1.log")).unwrap();
    fs::write(temp.path().join(MARKER_FILE_NAME), "crash-1.log").unwrap();

    assert!(dir.logs().is_empty());
    assert!(dir.read_all().is_empty());
    assert_eq!(dir.pending().unwrap().report, None);
}

#[test]
fn crash_write_reports_an_unwritable_directory() {
    let temp = tempdir().unwrap();
    let blocker = temp.path().join("file");
    fs::write(&blocker, "").unwrap();
    // A regular file where the directory should be: write fails, no panic.
    let dir = CrashLogDir::at(blocker.join(CRASH_DIR_NAME));
    assert!(dir.write("boom", at(0)).is_err());
}

#[test]
fn crash_file_names_are_validated() {
    assert!(is_crash_file_name("crash-20261201T040000.000Z.log"));
    assert!(is_crash_file_name("crash-20261201T040000.000Z-3.log"));
    for bad in [
        "crash-.log",
        "crash-../x.log",
        "crash-a.log",
        "unacknowledged",
        "crash-1.txt",
        "crash-1/2.log",
    ] {
        assert!(!is_crash_file_name(bad), "{bad}");
    }
}

#[test]
fn crash_redaction_hides_home_paths() {
    let text = "panicked at /home/alice/src/x.rs and /home/bob/y";
    assert_eq!(
        redact_home_paths(text, "/home/alice"),
        "panicked at $HOME/src/x.rs and $HOME/y"
    );
}
