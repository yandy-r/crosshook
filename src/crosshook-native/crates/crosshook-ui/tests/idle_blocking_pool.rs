//! YAN-2836 / GitHub #961: no `blocking-*` pool thread wakes `crosshook-ui` while idle.
//!
//! gpui's platform crates, `smol`, `async-fs`, `oo7` and the zbus 5 crates (`ashpd`,
//! `accesskit_unix`) all run work on the one process-wide `blocking` thread pool. The zbus 6 that
//! `crosshook-core`/`crosshook-app` use runs on zruntime instead, whose helper thread sleeps in its
//! reactor while idle. `blocking` 1.7.0 (smol-rs/blocking#75) stopped idle
//! threads from exiting below the thread limit, so each pool thread woke every 500 ms for the rest
//! of the process (smol-rs/blocking#83). The workspace holds `blocking` below 1.7 through this
//! crate's dev-dependency; this test fails on any release with that regression.
//!
//! The pool is global, so this file is its own test binary (own process) with a single test, and
//! nothing else in it touches the pool. Linux only: it reads the pool's threads by their
//! `blocking-*` names from `/proc/self/task`.
#![cfg(target_os = "linux")]
// Test driver on a test thread, never a UI thread: it reads `/proc` and waits for the pool's
// threads to exit, which has no event to await.
#![allow(clippy::disallowed_methods)]

use std::time::{Duration, Instant};

/// Interval between `/proc/self/task` reads while waiting for the pool to change.
const POLL: Duration = Duration::from_millis(25);

/// Number of this process's threads whose name starts with `blocking-`.
fn blocking_threads() -> usize {
    std::fs::read_dir("/proc/self/task")
        .expect("read /proc/self/task")
        .filter_map(|task| std::fs::read_to_string(task.ok()?.path().join("comm")).ok())
        .filter(|comm| comm.starts_with("blocking-"))
        .count()
}

/// Waits until `done` accepts the pool's thread count or `timeout` passes; returns the last count.
fn wait_for(done: impl Fn(usize) -> bool, timeout: Duration) -> usize {
    let start = Instant::now();
    loop {
        let count = blocking_threads();
        if done(count) || start.elapsed() >= timeout {
            return count;
        }
        std::thread::sleep(POLL);
    }
}

#[test]
fn idle_blocking_pool_threads_exit_instead_of_waking_every_500_ms() {
    assert_eq!(blocking_threads(), 0, "no pool thread before any work");

    // Two concurrent tasks, so the pool starts two threads (the `blocking-1`/`blocking-2` pair
    // seen idling on a desktop).
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    for _ in 0..2 {
        let done_tx = done_tx.clone();
        blocking::unblock(move || {
            // Long enough that a busy CI runner still sees the threads before they finish.
            std::thread::sleep(Duration::from_millis(500));
            done_tx.send(()).expect("test still waiting");
        })
        .detach();
    }
    // A new thread names itself after it starts, so its name can lag the spawn.
    assert!(
        wait_for(|n| n >= 1, Duration::from_secs(2)) >= 1,
        "the pool started a thread"
    );
    for _ in 0..2 {
        done_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("pool task finished");
    }

    // Idle threads exit 500 ms after their last task. With the regression they never exit and
    // each wakes twice a second instead.
    assert_eq!(
        wait_for(|n| n == 0, Duration::from_secs(5)),
        0,
        "idle blocking pool threads did not exit; they wake every 500 ms (smol-rs/blocking#83)"
    );

    // Gone for good: nothing restarts them while the process stays idle, so there is no periodic
    // wakeup left on the pool.
    let quiet = Instant::now();
    while quiet.elapsed() < Duration::from_millis(1_200) {
        assert_eq!(blocking_threads(), 0, "a pool thread came back while idle");
        std::thread::sleep(POLL);
    }
}
