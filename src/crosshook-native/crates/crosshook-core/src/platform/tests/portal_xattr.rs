//! Regression tests for the bounded, strictly decoded document-portal xattr
//! read shared by `normalize_flatpak_host_path` and the picked-path resolver
//! (YAN-2716).

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Barrier};
use std::time::{Duration, Instant};

use super::super::portal_xattr::{
    bounded_blocking_read, decode_portal_host_path, read_xattr_value_with, XattrReadLimits,
    MAX_PORTAL_HOST_PATH_XATTR_LEN,
};

/// A getter that writes `value` into the buffer like `getxattr(2)` does,
/// failing with `ERANGE` when the buffer is too small.
fn getter(value: &[u8]) -> impl FnOnce(&mut [u8]) -> io::Result<usize> + '_ {
    move |buffer| {
        if value.len() > buffer.len() {
            return Err(io::Error::from_raw_os_error(nix::libc::ERANGE));
        }
        buffer[..value.len()].copy_from_slice(value);
        Ok(value.len())
    }
}

#[test]
fn reads_a_value_up_to_the_bound() {
    let value = b"/home/user/game.exe";
    assert_eq!(read_xattr_value_with(getter(value)), Some(value.to_vec()));

    let mut longest = vec![b'a'; MAX_PORTAL_HOST_PATH_XATTR_LEN];
    longest[0] = b'/';
    assert_eq!(
        read_xattr_value_with(getter(&longest)),
        Some(longest.clone())
    );
}

#[test]
fn oversized_values_are_unreadable() {
    let mut oversized = vec![b'a'; MAX_PORTAL_HOST_PATH_XATTR_LEN + 1];
    oversized[0] = b'/';
    assert_eq!(read_xattr_value_with(getter(&oversized)), None);
}

#[test]
fn the_value_is_read_with_one_bounded_call() {
    // One call into a fixed buffer: a value that changes size between a size
    // probe and the read can no longer be observed, and the buffer never
    // grows with what the filesystem reports.
    let mut calls = 0;
    let mut buffer_len = 0;
    let value = read_xattr_value_with(|buffer| {
        calls += 1;
        buffer_len = buffer.len();
        getter(b"/home/user/game.exe")(buffer)
    });
    assert_eq!(value, Some(b"/home/user/game.exe".to_vec()));
    assert_eq!(calls, 1);
    assert_eq!(buffer_len, MAX_PORTAL_HOST_PATH_XATTR_LEN);
}

#[test]
fn a_value_that_grew_past_the_bound_is_unreadable() {
    // `getxattr(2)` reports ERANGE when the value no longer fits.
    assert_eq!(
        read_xattr_value_with(|_| Err(io::Error::from_raw_os_error(nix::libc::ERANGE))),
        None
    );
}

#[test]
fn missing_empty_and_failing_reads_are_unreadable() {
    assert_eq!(
        read_xattr_value_with(|_| Err(io::Error::from_raw_os_error(nix::libc::ENODATA))),
        None
    );
    assert_eq!(read_xattr_value_with(|_| Ok(0)), None);
}

#[test]
fn a_length_past_the_buffer_is_unreadable_not_a_panic() {
    assert_eq!(read_xattr_value_with(|buffer| Ok(buffer.len() + 1)), None);
}

#[test]
fn decode_strips_one_trailing_nul_and_never_trims() {
    assert_eq!(
        decode_portal_host_path(b"/home/user/game.exe\0"),
        Some("/home/user/game.exe")
    );
    assert_eq!(
        decode_portal_host_path(b"/home/user/game.exe "),
        Some("/home/user/game.exe ")
    );
    assert_eq!(
        decode_portal_host_path(b"/home/user/ game.exe\n\0"),
        Some("/home/user/ game.exe\n")
    );
}

#[test]
fn decode_rejects_nul_invalid_utf8_and_relative_values() {
    for raw in [
        &b"/home/user/game.exe\0\0"[..],
        b"/home/user/ga\0me.exe",
        b"/home/user/game\xff.exe",
        b"home/user/game.exe",
        b" /home/user/game.exe",
        b"",
        b"\0",
    ] {
        assert_eq!(decode_portal_host_path(raw), None, "for {raw:?}");
    }
}

#[test]
fn bounded_blocking_read_returns_the_value() {
    static LIMITS: XattrReadLimits = XattrReadLimits::new(8, 1);
    assert_eq!(
        bounded_blocking_read(&LIMITS, Duration::from_secs(5), || Some(b"/x".to_vec())),
        Some(b"/x".to_vec())
    );
    assert_eq!(
        bounded_blocking_read(&LIMITS, Duration::from_secs(5), || None),
        None
    );
    assert_eq!(LIMITS.stalled(), 0);
}

#[test]
fn concurrent_reads_that_answer_in_time_are_never_skipped() {
    static LIMITS: XattrReadLimits = XattrReadLimits::new(8, 1);
    // Every reader waits until all of them are running, so they overlap.
    let readers = 4;
    let barrier = Arc::new(Barrier::new(readers));
    let handles: Vec<_> = (0..readers)
        .map(|_| {
            let barrier = Arc::clone(&barrier);
            std::thread::spawn(move || {
                bounded_blocking_read(&LIMITS, Duration::from_secs(30), move || {
                    barrier.wait();
                    Some(b"/x".to_vec())
                })
            })
        })
        .collect();
    for handle in handles {
        assert_eq!(handle.join().unwrap(), Some(b"/x".to_vec()));
    }
    assert_eq!(LIMITS.stalled(), 0);
}

#[test]
fn bounded_blocking_read_gives_up_after_the_timeout() {
    static LIMITS: XattrReadLimits = XattrReadLimits::new(8, 1);
    let (release, stalled) = mpsc::channel::<()>();
    let started = Instant::now();
    let value = bounded_blocking_read(&LIMITS, Duration::from_millis(50), move || {
        let _ = stalled.recv();
        Some(b"/late".to_vec())
    });
    assert_eq!(value, None);
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(LIMITS.stalled(), 1);

    // The stalled read is counted, so a further read is skipped at once
    // instead of stacking another stuck thread.
    let called = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&called);
    assert_eq!(
        bounded_blocking_read(&LIMITS, Duration::from_secs(5), move || {
            flag.store(true, Ordering::SeqCst);
            Some(b"/x".to_vec())
        }),
        None
    );
    assert!(!called.load(Ordering::SeqCst));

    // Once the stalled read returns, it is no longer counted.
    release.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while LIMITS.stalled() != 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(LIMITS.stalled(), 0);
    assert_eq!(
        bounded_blocking_read(&LIMITS, Duration::from_secs(5), || Some(b"/x".to_vec())),
        Some(b"/x".to_vec())
    );
}

#[test]
fn a_panicking_read_is_unreadable_and_not_counted() {
    static LIMITS: XattrReadLimits = XattrReadLimits::new(8, 1);
    assert_eq!(
        bounded_blocking_read(&LIMITS, Duration::from_secs(5), || panic!("read failed")),
        None
    );
    assert_eq!(LIMITS.stalled(), 0);
}

#[test]
fn reads_past_the_in_flight_cap_are_skipped() {
    static LIMITS: XattrReadLimits = XattrReadLimits::new(1, 8);
    let (release, blocked) = mpsc::channel::<()>();
    let (started_tx, started_rx) = mpsc::channel::<()>();
    let first = std::thread::spawn(move || {
        bounded_blocking_read(&LIMITS, Duration::from_secs(30), move || {
            started_tx.send(()).unwrap();
            let _ = blocked.recv();
            Some(b"/first".to_vec())
        })
    });
    started_rx.recv().unwrap();
    assert_eq!(LIMITS.in_flight(), 1);

    // A burst caller is skipped even though nothing has timed out yet.
    let called = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&called);
    assert_eq!(
        bounded_blocking_read(&LIMITS, Duration::from_secs(5), move || {
            flag.store(true, Ordering::SeqCst);
            Some(b"/x".to_vec())
        }),
        None
    );
    assert!(!called.load(Ordering::SeqCst));
    assert_eq!(LIMITS.stalled(), 0);

    release.send(()).unwrap();
    assert_eq!(first.join().unwrap(), Some(b"/first".to_vec()));
    let deadline = Instant::now() + Duration::from_secs(5);
    while LIMITS.in_flight() != 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(LIMITS.in_flight(), 0);
}
