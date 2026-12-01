use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command as StdCommand, Stdio};
use std::time::{Duration, Instant};

use super::super::host_fs::{
    bounded_host_read_command, drain_bounded_with, host_read_file_bytes_bounded_with,
    keep_first_bytes, HOST_READ_BLOCK_BYTES,
};

const MAX_IMPORT_BYTES: u64 = 5 * 1024 * 1024;

fn args(cmd: &StdCommand) -> Vec<String> {
    cmd.get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect()
}

/// A named file path inside a fresh temp dir; keep the `TempDir` alive for
/// the read so the file is cleaned up afterwards.
fn temp_path(name: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(name);
    (dir, path)
}

#[test]
fn host_read_command_is_a_bounded_dd_bound_to_the_lifecycle_gateway_under_flatpak() {
    let path = Path::new("/home/deck/Pictures/My Cover #1.png");
    let flatpak = bounded_host_read_command(path, MAX_IMPORT_BYTES, true).unwrap();
    assert_eq!(flatpak.get_program(), "flatpak-spawn");
    // `--watch-bus` binds the host dd to the proxy, so the timeout kill of the
    // proxy ends it too. 5 MiB + 1 byte needs 81 blocks of 64 KiB (80 blocks
    // are exactly 5 MiB).
    assert_eq!(
        args(&flatpak),
        [
            "--host",
            "--watch-bus",
            "dd",
            "if=/home/deck/Pictures/My Cover #1.png",
            "bs=65536",
            "count=81",
        ]
    );

    // Natively nothing is wrapped.
    let native = bounded_host_read_command(path, MAX_IMPORT_BYTES, false).unwrap();
    assert_eq!(native.get_program(), "dd");
    assert_eq!(args(&native)[1..], ["bs=65536", "count=81"]);

    for (max_bytes, blocks) in [
        (0_u64, 1_u64),
        (HOST_READ_BLOCK_BYTES, 2),
        (MAX_IMPORT_BYTES - 1, 80),
    ] {
        let cmd = bounded_host_read_command(path, max_bytes, false).unwrap();
        assert_eq!(args(&cmd).last().unwrap(), &format!("count={blocks}"));
    }
}

#[test]
fn host_read_command_refuses_relative_paths_before_running_anything() {
    for relative in ["cover.png", "./cover.png", ""] {
        let error = bounded_host_read_command(Path::new(relative), MAX_IMPORT_BYTES, true)
            .expect_err("a relative path must be refused");
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
        assert!(!error.to_string().contains("cover.png"), "{error}");
    }
}

#[test]
fn host_read_returns_the_exact_bytes_of_a_file_across_block_boundaries() {
    let (_dir, path) = temp_path("cover.png");
    // 70_000 bytes: more than one 64 KiB block, with a partial last block.
    let bytes: Vec<u8> = (0..70_000_u32).map(|index| (index % 251) as u8).collect();
    std::fs::write(&path, &bytes).unwrap();
    assert_eq!(
        host_read_file_bytes_bounded_with(&path, MAX_IMPORT_BYTES, false).unwrap(),
        bytes
    );
}

#[test]
fn host_read_accepts_an_exact_limit_file_and_keeps_one_byte_past_it() {
    let (_limit_dir, limit) = temp_path("limit.png");
    let exact = vec![7u8; MAX_IMPORT_BYTES as usize];
    std::fs::write(&limit, &exact).unwrap();
    assert_eq!(
        host_read_file_bytes_bounded_with(&limit, MAX_IMPORT_BYTES, false)
            .unwrap()
            .len() as u64,
        MAX_IMPORT_BYTES
    );

    let (_over_dir, over) = temp_path("over.png");
    let mut oversized = exact.clone();
    oversized.extend([9u8; 100]);
    std::fs::write(&over, &oversized).unwrap();
    let kept = host_read_file_bytes_bounded_with(&over, MAX_IMPORT_BYTES, false).unwrap();
    assert_eq!(kept.len() as u64, MAX_IMPORT_BYTES + 1);
    assert_eq!(kept[..MAX_IMPORT_BYTES as usize], exact[..]);
    // The one extra byte is the first byte of the extension, not the 100th.
    assert_eq!(kept[MAX_IMPORT_BYTES as usize], 9);
}

#[test]
fn host_read_of_a_file_past_the_block_cap_still_stops_at_cap_bytes() {
    let (_dir, path) = temp_path("huge.png");
    // Larger than `dd` itself is allowed to copy (81 blocks).
    let bytes = vec![3u8; (HOST_READ_BLOCK_BYTES * 81) as usize + 10_000];
    std::fs::write(&path, &bytes).unwrap();
    let kept = host_read_file_bytes_bounded_with(&path, MAX_IMPORT_BYTES, false).unwrap();
    assert_eq!(kept.len() as u64, MAX_IMPORT_BYTES + 1);
    assert!(kept.iter().all(|byte| *byte == 3));
}

#[test]
fn host_read_failures_are_fixed_and_never_echo_the_path() {
    let path = Path::new("/nonexistent-crosshook-host-read/secret-cover.png");
    let error = host_read_file_bytes_bounded_with(path, MAX_IMPORT_BYTES, false).unwrap_err();
    assert_eq!(error.to_string(), "host file read failed");
    assert!(!error.to_string().contains("secret-cover"));

    // A directory opens but cannot be read as a stream: dd fails, the text stays fixed.
    let dir = tempfile::tempdir().unwrap();
    let error = host_read_file_bytes_bounded_with(dir.path(), MAX_IMPORT_BYTES, false).unwrap_err();
    assert_eq!(error.to_string(), "host file read failed");
}

#[test]
fn keep_first_bytes_retains_only_the_cap_and_drains_to_eof() {
    struct Counting<'a> {
        cursor: std::io::Cursor<Vec<u8>>,
        consumed: &'a mut usize,
    }
    impl Read for Counting<'_> {
        fn read(&mut self, output: &mut [u8]) -> std::io::Result<usize> {
            let read = self.cursor.read(output)?;
            *self.consumed += read;
            Ok(read)
        }
    }
    let source: Vec<u8> = (0..200_000_u32).map(|index| index as u8).collect();
    let mut consumed = 0;
    let kept = keep_first_bytes(
        &mut Counting {
            cursor: std::io::Cursor::new(source.clone()),
            consumed: &mut consumed,
        },
        150_000,
    )
    .unwrap();
    assert_eq!(kept, source[..150_000]);
    assert_eq!(
        consumed,
        source.len(),
        "the rest is drained, not left in the pipe"
    );

    let mut empty = std::io::Cursor::new(Vec::new());
    assert_eq!(keep_first_bytes(&mut empty, 10).unwrap(), Vec::<u8>::new());
}

#[test]
fn a_host_read_that_never_finishes_is_killed_after_the_timeout() {
    let mut cmd = StdCommand::new("sleep");
    cmd.arg("30").stdout(Stdio::piped()).stdin(Stdio::null());
    let started = Instant::now();
    let error = drain_bounded_with(cmd, 16, Duration::from_millis(150)).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
    assert_eq!(error.to_string(), "host file read timed out");
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "the child was not killed"
    );
}

#[test]
fn a_child_without_captured_stdout_is_rejected_before_it_runs() {
    let cmd = StdCommand::new("true");
    let error = drain_bounded_with(cmd, 16, Duration::from_secs(1)).unwrap_err();
    assert_eq!(error.to_string(), "host file read failed");
}

#[test]
fn a_missing_host_program_fails_with_a_fixed_message() {
    let error = drain_bounded_with(
        StdCommand::new("crosshook-no-such-host-tool"),
        16,
        Duration::from_secs(1),
    )
    .unwrap_err();
    assert_eq!(error.to_string(), "host file read failed");
    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
}
