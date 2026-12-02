//! Tests for the host-side prefix sweep. They run the real script locally:
//! outside Flatpak the gateway's host command is a plain `sh`, so "the host"
//! is this machine.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use super::{parse_report, passes_for, sweep_on_host, sweep_on_host_with};
use crate::jobs::PrefixSweep;

/// Upper bound for every wait that must not hang.
pub(super) const TIMEOUT: Duration = Duration::from_secs(10);
/// A grace long enough for the script to kill and rescan.
pub(super) const GRACE: Duration = Duration::from_secs(2);

/// A canonical `<dir>/real/compat/pfx` prefix and a `<dir>/alias` symlink to
/// `<dir>/real`.
fn prefix_with_alias(dir: &Path) -> (PathBuf, PathBuf) {
    let real = dir.join("real");
    fs::create_dir_all(real.join("compat/pfx")).unwrap();
    std::os::unix::fs::symlink(&real, dir.join("alias")).unwrap();
    let prefix = fs::canonicalize(real.join("compat/pfx")).unwrap();
    (prefix, dir.join("alias"))
}

/// Starts a process that, like wineserver, left our session (`setsid`) and
/// was reparented away, with only `env` to find it by. Returns its pid.
pub(super) fn spawn_escapee(dir: &Path, name: &str, env: &[(&str, &Path)]) -> u32 {
    let pid_file = dir.join(format!("{name}.pid"));
    let assignments = env
        .iter()
        .map(|(key, value)| format!("{key}={}", value.display()))
        .collect::<Vec<_>>();
    let status = Command::new("sh")
        .arg("-c")
        .arg("pid_file=$1; shift; env \"$@\" setsid sh -c 'echo $$ > \"$0\"; exec sleep 60' \"$pid_file\" &")
        .arg("sh")
        .arg(&pid_file)
        .args(&assignments)
        .status()
        .unwrap();
    assert!(status.success());
    let deadline = Instant::now() + TIMEOUT;
    loop {
        if let Some(pid) = fs::read_to_string(&pid_file)
            .ok()
            .and_then(|text| text.trim().parse().ok())
        {
            return pid;
        }
        assert!(
            Instant::now() < deadline,
            "no pid in {}",
            pid_file.display()
        );
        thread::sleep(Duration::from_millis(10));
    }
}

/// Whether `pid` still exists and is not a zombie.
pub(super) fn alive(pid: u32) -> bool {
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

/// `SIGKILL`s a test process that must not outlive the test.
pub(super) fn reap(pid: u32) {
    let _ = nix::sys::signal::kill(
        nix::unistd::Pid::from_raw(i32::try_from(pid).unwrap()),
        nix::sys::signal::Signal::SIGKILL,
    );
}

/// Waits until `pid` is gone (reparented escapees are reaped by init).
pub(super) fn wait_gone(pid: u32) -> bool {
    let deadline = Instant::now() + TIMEOUT;
    while alive(pid) {
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(10));
    }
    true
}

fn sh() -> Command {
    Command::new("sh")
}

#[test]
fn host_sweep_kills_a_process_that_left_its_session_via_an_alias() {
    let dir = tempfile::tempdir().unwrap();
    let (prefix, alias) = prefix_with_alias(dir.path());
    let escapee = spawn_escapee(
        dir.path(),
        "escapee",
        &[("WINEPREFIX", &alias.join("compat/pfx"))],
    );

    let sweep = sweep_on_host(&prefix, GRACE);

    assert_eq!(sweep, PrefixSweep::Clear);
    assert!(
        wait_gone(escapee),
        "escapee {escapee} survived the host sweep"
    );
}

#[test]
fn host_sweep_matches_a_compat_data_root_whose_pfx_is_the_prefix() {
    let dir = tempfile::tempdir().unwrap();
    let (prefix, _) = prefix_with_alias(dir.path());
    let compat_root = prefix.parent().unwrap().to_path_buf();
    let escapee = spawn_escapee(
        dir.path(),
        "proton",
        &[("STEAM_COMPAT_DATA_PATH", &compat_root)],
    );

    let sweep = sweep_on_host(&prefix, GRACE);

    assert_eq!(sweep, PrefixSweep::Clear);
    assert!(wait_gone(escapee));
}

#[test]
fn host_sweep_leaves_sibling_prefixes_and_sandboxed_processes_alone() {
    let dir = tempfile::tempdir().unwrap();
    let (prefix, _) = prefix_with_alias(dir.path());
    let sibling = dir.path().join("real/compat/pfx-other");
    fs::create_dir_all(&sibling).unwrap();
    let neighbour = spawn_escapee(dir.path(), "neighbour", &[("WINEPREFIX", &sibling)]);
    // Relative values and other variables never name a prefix.
    let unrelated = spawn_escapee(
        dir.path(),
        "unrelated",
        &[
            ("HOME", &prefix),
            ("WINEPREFIX", Path::new("real/compat/pfx")),
        ],
    );
    // A process inside a Flatpak sandbox (CrossHook itself, or another app)
    // carries FLATPAK_ID; the host sweep never signals it.
    let sandboxed = spawn_escapee(
        dir.path(),
        "sandboxed",
        &[
            ("WINEPREFIX", &prefix),
            ("FLATPAK_ID", Path::new("dev.crosshook.CrossHook")),
        ],
    );

    let sweep = sweep_on_host(&prefix, GRACE);

    let survived = (alive(neighbour), alive(unrelated), alive(sandboxed));
    reap(neighbour);
    reap(unrelated);
    reap(sandboxed);
    assert_eq!(sweep, PrefixSweep::Clear);
    assert_eq!(survived, (true, true, true));
}

#[test]
fn host_sweep_ignores_prefix_text_embedded_in_another_variable() {
    let dir = tempfile::tempdir().unwrap();
    let (prefix, _) = prefix_with_alias(dir.path());
    // A multiline value whose second line looks like a prefix variable is
    // still one entry of another variable, not a WINEPREFIX.
    let note = PathBuf::from(format!(
        "example configuration:\nWINEPREFIX={}",
        prefix.display()
    ));
    let bystander = spawn_escapee(dir.path(), "bystander", &[("UNRELATED_NOTE", &note)]);

    let sweep = sweep_on_host(&prefix, GRACE);

    let survived = alive(bystander);
    reap(bystander);
    assert_eq!(sweep, PrefixSweep::Clear);
    assert!(
        survived,
        "a process was killed for text inside another variable"
    );
}

#[test]
fn host_sweep_never_signals_itself_or_its_ancestors() {
    let dir = tempfile::tempdir().unwrap();
    let (prefix, _) = prefix_with_alias(dir.path());
    let marker = dir.path().join("wrapper-survived");
    // The launcher is a wrapper shell (an ancestor of the script) that, like
    // the script itself, carries the prefix in its environment. It writes the
    // marker only if it outlives the script.
    let mut launcher = sh();
    launcher
        .env("WINEPREFIX", &prefix)
        .arg("-c")
        .arg("marker=$1; shift; sh \"$@\"; status=$?; : > \"$marker\"; exit $status")
        .arg("wrapper")
        .arg(&marker);

    let sweep = sweep_on_host_with(&prefix, None, GRACE, launcher, TIMEOUT);

    assert_eq!(sweep, PrefixSweep::Clear);
    assert!(marker.exists(), "the script's ancestor was signalled");
}

#[test]
fn host_sweep_without_grace_reports_survivors_without_killing() {
    let dir = tempfile::tempdir().unwrap();
    let (prefix, _) = prefix_with_alias(dir.path());
    let user = spawn_escapee(dir.path(), "user", &[("WINEPREFIX", &prefix)]);

    let sweep = sweep_on_host(&prefix, Duration::ZERO);

    let survived = alive(user);
    reap(user);
    assert_eq!(sweep, PrefixSweep::Incomplete { survivors: 1 });
    assert!(survived, "a zero-grace sweep killed a process");
}

#[test]
fn host_sweep_fails_closed_when_the_host_command_cannot_run_or_report() {
    let prefix = Path::new("/nonexistent/crosshook-prefix");
    let missing = Command::new("/nonexistent/crosshook-host-shell");
    assert_eq!(
        sweep_on_host_with(prefix, None, GRACE, missing, TIMEOUT),
        PrefixSweep::Incomplete { survivors: 0 }
    );

    // Exits without the final report line (the flatpak-spawn proxy failing).
    let mut silent = sh();
    silent.arg("-c").arg("exit 0");
    assert_eq!(
        sweep_on_host_with(prefix, None, GRACE, silent, TIMEOUT),
        PrefixSweep::Incomplete { survivors: 0 }
    );

    // A verdict from a command that then failed is not trusted.
    let mut failed = sh();
    failed.arg("-c").arg("echo clear; exit 1");
    assert_eq!(
        sweep_on_host_with(prefix, None, GRACE, failed, TIMEOUT),
        PrefixSweep::Incomplete { survivors: 0 }
    );
}

#[test]
fn host_sweep_fails_closed_when_host_tools_are_missing() {
    let dir = tempfile::tempdir().unwrap();
    let (prefix, _) = prefix_with_alias(dir.path());
    let user = spawn_escapee(dir.path(), "user", &[("WINEPREFIX", &prefix)]);
    // A host whose PATH lacks the tools the scan needs must not say `clear`.
    // `/bin/sh` by path: with PATH changed, `Command` would look `sh` up there.
    let mut bare = Command::new("/bin/sh");
    bare.env("PATH", dir.path().join("empty-bin"));

    let sweep = sweep_on_host_with(&prefix, None, GRACE, bare, TIMEOUT);

    let survived = alive(user);
    reap(user);
    assert_eq!(sweep, PrefixSweep::Incomplete { survivors: 0 });
    assert!(survived);
}

#[test]
fn host_sweep_is_bounded_when_the_host_command_hangs() {
    let prefix = Path::new("/nonexistent/crosshook-prefix");
    let mut hung = sh();
    hung.arg("-c").arg("exec sleep 30");
    let started = Instant::now();

    let sweep = sweep_on_host_with(
        prefix,
        None,
        Duration::ZERO,
        hung,
        Duration::from_millis(300),
    );

    assert_eq!(sweep, PrefixSweep::Incomplete { survivors: 0 });
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn host_sweep_clears_an_empty_or_unused_prefix() {
    let dir = tempfile::tempdir().unwrap();
    let (prefix, _) = prefix_with_alias(dir.path());
    assert_eq!(sweep_on_host(&prefix, GRACE), PrefixSweep::Clear);
    assert_eq!(sweep_on_host(Path::new(""), GRACE), PrefixSweep::Clear);
}

#[test]
fn report_parsing_requires_a_final_verdict() {
    assert_eq!(parse_report("clear\n"), Some(PrefixSweep::Clear));
    assert_eq!(
        parse_report("killed 12\nkilled 13\nsurvivors 2\n"),
        Some(PrefixSweep::Incomplete { survivors: 2 })
    );
    assert_eq!(parse_report("killed 12\nclear\n"), Some(PrefixSweep::Clear));
    assert_eq!(parse_report(""), None);
    assert_eq!(parse_report("killed 12\n"), None);
    assert_eq!(parse_report("error unreadable-proc\n"), None);
    assert_eq!(parse_report("survivors many\n"), None);
}

#[test]
fn passes_cover_the_grace_at_the_poll_interval() {
    assert_eq!(passes_for(Duration::ZERO), 0);
    assert_eq!(passes_for(Duration::from_millis(1)), 1);
    assert_eq!(passes_for(Duration::from_millis(50)), 1);
    assert_eq!(passes_for(Duration::from_millis(51)), 2);
    assert_eq!(passes_for(Duration::from_secs(1)), 20);
}
