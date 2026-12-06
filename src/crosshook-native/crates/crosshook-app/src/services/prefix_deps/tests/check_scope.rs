//! YAN-2832: a hung `list-installed` check ends with every process it started
//! (including Wine stand-ins that left its process group and session) at its
//! timeout, on cancel and on app shutdown, bounded, and never takes another
//! process on the prefix with it.

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crosshook_core::prefix_deps::runner::{CheckRequest, CHECK_SCOPE_ENV};
use crosshook_core::prefix_deps::{PrefixDepsError, PrefixDepsTool};
use nix::sys::signal::{kill, Signal};
use nix::unistd::Pid;
use tokio_util::sync::CancellationToken;

use super::super::check_job::{
    default_scope_sweep, left_processes_behind, supervised_check, ScopeSweep,
};
use super::helpers::{set_mode, Harness, PROFILE};
use super::install::{packages, raw_prefix};
use crate::jobs::{JobRegistry, PrefixSweep};
use crate::services::process::sweep::SWEEP_GRACE;
use crate::{App, AppErrorKind};

const CHECK_TIMEOUT: Duration = Duration::from_secs(2);
/// Upper bound so a regression fails instead of hanging the suite.
const HANG_GUARD: Duration = Duration::from_secs(20);

/// A hung check tool: ignores `SIGINT`/`SIGTERM`/`SIGHUP`, records its pid,
/// starts a "wineserver" that leaves its group and session (and ignores them
/// too) and records its pid, then hangs.
fn hung_tool(dir: &Path) -> String {
    let path = dir.join("hung-winetricks");
    fs::write(
        &path,
        format!(
            "#!/bin/sh\ntrap '' INT TERM HUP\necho $$ > '{tool}'\nsetsid sh -c 'echo $$ > \"$0\"; exec sleep 300' '{wine}' &\nsleep 300\n",
            wine = dir.join("wine.pid").display(),
            tool = dir.join("tool.pid").display(),
        ),
    )
    .unwrap();
    set_mode(&path, 0o755);
    path.to_string_lossy().into_owned()
}

/// Pids the hung tool recorded: (tool, escaped "wineserver").
fn hung_pids(dir: &Path) -> (u32, u32) {
    let read = |name: &str| -> Option<u32> {
        fs::read_to_string(dir.join(name)).ok()?.trim().parse().ok()
    };
    (read("tool.pid").unwrap(), read("wine.pid").unwrap())
}

/// Waits (polling the file system, bounded) until the hung tool and its
/// escaped "wineserver" are up.
async fn wait_until_hung(dir: &Path) {
    let deadline = Instant::now() + HANG_GUARD;
    while !(dir.join("tool.pid").exists() && dir.join("wine.pid").exists()) {
        assert!(Instant::now() < deadline, "the hung tool never started");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

fn alive(pid: u32) -> bool {
    fs::read_to_string(format!("/proc/{pid}/stat"))
        .ok()
        .and_then(|stat| {
            stat.get(stat.rfind(')')? + 2..)?
                .chars()
                .next()
                .map(|state| state != 'Z')
        })
        .unwrap_or(false)
}

/// Whether `pid` is gone within a bounded wait (escapees are reaped by init).
async fn gone(pid: u32) -> bool {
    let deadline = Instant::now() + Duration::from_secs(5);
    while alive(pid) {
        if Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    true
}

fn reap(pid: u32) {
    let _ = kill(Pid::from_raw(i32::try_from(pid).unwrap()), Signal::SIGKILL);
}

/// A "game" on the same prefix, without the check's scope marker.
struct Game(std::process::Child);

impl Game {
    fn start(prefix: &Path) -> Self {
        Self(
            std::process::Command::new("sleep")
                .arg("300")
                .env("WINEPREFIX", prefix)
                .env_remove(CHECK_SCOPE_ENV)
                .spawn()
                .unwrap(),
        )
    }

    fn alive(&mut self) -> bool {
        matches!(self.0.try_wait(), Ok(None))
    }
}

impl Drop for Game {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Asserts the hung tool and its escaped "wineserver" are gone, then reaps
/// leftovers either way.
async fn assert_check_tree_gone(dir: &Path) {
    let (tool, wine) = hung_pids(dir);
    let (tool_gone, wine_gone) = (gone(tool).await, gone(wine).await);
    // Only survivors: a pid that is gone may already belong to someone else.
    for (pid, gone) in [(tool, tool_gone), (wine, wine_gone)] {
        if !gone {
            reap(pid);
        }
    }
    assert!(tool_gone, "the hung check tool survived");
    assert!(wine_gone, "the check's escaped Wine process survived");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hung_check_ends_with_its_whole_tree_at_the_timeout() {
    let h = Harness::new();
    let tool = hung_tool(h.dir.path());
    let mut game = Game::start(h.pfx());
    let service = h
        .service(JobRegistry::default(), &tool)
        .with_check_timeout(CHECK_TIMEOUT);

    let started = Instant::now();
    let error = tokio::time::timeout(
        HANG_GUARD,
        service.check(PROFILE.to_string(), raw_prefix(&h), packages()),
    )
    .await
    .expect("the check must end at its timeout")
    .unwrap_err();
    let elapsed = started.elapsed();

    assert_eq!(error.kind(), AppErrorKind::Unavailable, "{error:?}");
    assert_check_tree_gone(h.dir.path()).await;
    assert!(
        game.alive(),
        "the check's sweep killed a game on the prefix"
    );
    // Timeout, the scoped sweep's grace, and slack for a loaded machine.
    let bound = CHECK_TIMEOUT + SWEEP_GRACE + Duration::from_secs(3);
    assert!(elapsed < bound, "the check took {elapsed:?}");
}

/// A request for the hung tool on `h`'s prefix with `scope`.
fn hung_request(h: &Harness, tool: &str, scope: &str) -> CheckRequest {
    CheckRequest {
        binary_path: tool.to_string(),
        prefix_path: raw_prefix(h),
        tool: PrefixDepsTool::Winetricks,
        steam_app_id: None,
        proton_path: Some(h.proton.clone()),
        scope: Some(scope.to_string()),
        timeout: HANG_GUARD,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancelled_check_ends_with_its_whole_tree() {
    let h = Harness::new();
    let tool = hung_tool(h.dir.path());
    let mut game = Game::start(h.pfx());
    let cancel = CancellationToken::new();
    let check = tokio::spawn(supervised_check(
        hung_request(&h, &tool, "cancelscope"),
        "cancelscope".to_string(),
        cancel.clone(),
        default_scope_sweep(),
    ));
    wait_until_hung(h.dir.path()).await;

    let started = Instant::now();
    cancel.cancel();
    let error = tokio::time::timeout(HANG_GUARD, check)
        .await
        .expect("a cancelled check must end")
        .unwrap()
        .unwrap_err();

    assert_eq!(error.kind(), AppErrorKind::Cancelled, "{error:?}");
    assert!(started.elapsed() < SWEEP_GRACE + Duration::from_secs(3));
    assert_check_tree_gone(h.dir.path()).await;
    assert!(
        game.alive(),
        "the check's sweep killed a game on the prefix"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn app_shutdown_ends_a_hung_check_within_the_shutdown_bound() {
    let h = Harness::new();
    let tool = hung_tool(h.dir.path());
    let mut game = Game::start(h.pfx());
    let app = App::with_handle(tokio::runtime::Handle::current());
    let service = h.service(app.jobs().clone(), &tool);
    let prefix = raw_prefix(&h);
    let check =
        tokio::spawn(async move { service.check(PROFILE.to_string(), prefix, packages()).await });
    wait_until_hung(h.dir.path()).await;

    let started = Instant::now();
    let finished = app.shutdown(App::DEFAULT_SHUTDOWN_TIMEOUT).await;
    let elapsed = started.elapsed();
    let error = tokio::time::timeout(HANG_GUARD, check)
        .await
        .expect("the check must end on shutdown")
        .unwrap()
        .unwrap_err();

    assert!(finished, "app shutdown timed out waiting for the check");
    assert!(elapsed < App::DEFAULT_SHUTDOWN_TIMEOUT, "{elapsed:?}");
    assert_eq!(error.kind(), AppErrorKind::Cancelled, "{error:?}");
    assert_check_tree_gone(h.dir.path()).await;
    assert!(
        game.alive(),
        "the check's sweep killed a game on the prefix"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn check_that_exits_by_itself_is_never_swept() {
    let h = Harness::new();
    let tool = h.dir.path().join("quick-winetricks");
    fs::write(&tool, "#!/bin/sh\necho dotnet48\n").unwrap();
    set_mode(&tool, 0o755);
    let sweeps = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&sweeps);
    let sweep: ScopeSweep = Arc::new(move |_, _| {
        counter.fetch_add(1, Ordering::SeqCst);
        PrefixSweep::Clear
    });
    let service = h
        .service(JobRegistry::default(), &tool.to_string_lossy())
        .with_scope_sweep(sweep);

    let statuses = service
        .check(PROFILE.to_string(), raw_prefix(&h), packages())
        .await
        .unwrap();

    assert_eq!(statuses.len(), 1);
    assert_eq!(sweeps.load(Ordering::SeqCst), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn timed_out_check_sweeps_its_own_scope_on_its_prefix() {
    let h = Harness::new();
    let tool = hung_tool(h.dir.path());
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let record = Arc::clone(&seen);
    let real = default_scope_sweep();
    let sweep: ScopeSweep = Arc::new(move |prefix, scope| {
        record
            .lock()
            .unwrap()
            .push((prefix.to_path_buf(), scope.to_string()));
        real(prefix, scope)
    });
    let service = h
        .service(JobRegistry::default(), &tool)
        .with_check_timeout(CHECK_TIMEOUT)
        .with_scope_sweep(sweep);

    let _ = service
        .check(PROFILE.to_string(), raw_prefix(&h), packages())
        .await
        .unwrap_err();

    assert_check_tree_gone(h.dir.path()).await;
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0].0, h.prefix_root);
    let scope = &seen[0].1;
    assert!(
        scope.len() == 32 && scope.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "{scope:?}"
    );
}

fn failed(exit_code: Option<i32>) -> Result<Vec<String>, PrefixDepsError> {
    Err(PrefixDepsError::ProcessFailed {
        exit_code,
        stderr: String::new(),
        hint: None,
    })
}

#[test]
fn only_checks_that_did_not_exit_by_themselves_are_swept() {
    // Cancelled, or timed out.
    assert!(left_processes_behind(None));
    assert!(left_processes_behind(Some(&Err(
        PrefixDepsError::Timeout { seconds: 30 }
    ))));
    // Signal deaths: none natively, `128 + signal` through flatpak-spawn.
    for code in [None, Some(129), Some(137), Some(143), Some(192)] {
        assert!(left_processes_behind(Some(&failed(code))), "{code:?}");
    }
    // Exits the tool chose, and a finished check.
    for code in [Some(0), Some(1), Some(2), Some(127), Some(128), Some(193)] {
        assert!(!left_processes_behind(Some(&failed(code))), "{code:?}");
    }
    assert!(!left_processes_behind(Some(&Ok(vec![
        "dotnet48".to_string()
    ]))));
    let invalid = Err(PrefixDepsError::ValidationError("bad".to_string()));
    assert!(!left_processes_behind(Some(&invalid)));
}
