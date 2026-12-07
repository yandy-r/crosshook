//! Runner tests. Fake host tools are `sh` scripts in a temp dir.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use nix::sys::signal::{kill, Signal};
use nix::unistd::Pid;

mod bounded;
mod check;
mod env_isolation;
mod install;
mod normalize;
mod proton_select;
mod proton_wine;
mod restore;
mod sanitize;
mod setup;
mod snapshot;

/// An unscoped winetricks check request with the default timeout.
fn winetricks_check(
    binary: &str,
    prefix: &str,
    proton: Option<&str>,
) -> crate::prefix_deps::runner::CheckRequest {
    crate::prefix_deps::runner::CheckRequest {
        binary_path: binary.to_string(),
        prefix_path: prefix.to_string(),
        tool: crate::prefix_deps::PrefixDepsTool::Winetricks,
        steam_app_id: None,
        proton_path: proton.map(str::to_string),
        scope: None,
        timeout: crate::prefix_deps::runner::CHECK_TIMEOUT,
    }
}

/// Create a fake shell script that acts as winetricks/protontricks.
///
/// A child `/bin/sh` creates the file, so this test process never holds a
/// writable descriptor to it. If it did, a sibling test's `fork` could inherit
/// that descriptor until its `exec`, and running the script in that window
/// fails with `ETXTBSY` (YAN-2811). The writer gets a fixed `PATH` because
/// other tests swap the process-wide one.
fn make_fake_binary(dir: &Path, name: &str, script: &str) -> String {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let path = dir.join(name);
    let mut writer = Command::new("/bin/sh")
        .args(["-c", "cat > \"$1\" && chmod 755 \"$1\"", "sh"])
        .arg(&path)
        .env_clear()
        .env("PATH", FIXED_PATH)
        .stdin(Stdio::piped())
        .spawn()
        .expect("spawn the fake binary writer");
    writer
        .stdin
        .take()
        .expect("writer stdin")
        .write_all(script.as_bytes())
        .expect("write the fake binary");
    let status = writer.wait().expect("wait for the fake binary writer");
    assert!(status.success(), "fake binary writer failed: {status}");
    path.to_string_lossy().into_owned()
}

/// `PATH` for fixture processes, independent of the process-wide one that
/// `prefix_deps::detection` tests swap while they run.
const FIXED_PATH: &str = "/usr/bin:/bin";

/// Shell line that pins `PATH` to [`FIXED_PATH`] in a fixture script, so its
/// `sleep`/`dirname` calls resolve while a `detection` test swaps the
/// process-wide `PATH`.
fn pin_path_sh() -> String {
    format!("PATH='{FIXED_PATH}'; export PATH")
}

/// How long a fixture may take to record a pid, or a killed process to go.
const OBSERVE_DEADLINE: Duration = Duration::from_secs(5);

/// Polls `probe` every few milliseconds until it yields a value, giving up
/// after [`OBSERVE_DEADLINE`].
fn poll_until<T>(mut probe: impl FnMut() -> Option<T>) -> Option<T> {
    let deadline = Instant::now() + OBSERVE_DEADLINE;
    loop {
        if let Some(value) = probe() {
            return Some(value);
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Shell line that records `value` (such as `$$` or `$!`) in `pid_file`.
///
/// It writes a temp file and renames it, so a reader never sees the empty or
/// partial file that a plain `>` redirect leaves between truncate and write.
fn record_pid_sh(value: &str, pid_file: &Path) -> String {
    let pid_file = pid_file.display();
    format!("printf '%s' \"{value}\" > '{pid_file}.tmp' && /bin/mv '{pid_file}.tmp' '{pid_file}'")
}

fn read_recorded_pid(pid_file: &Path) -> Option<Pid> {
    let text = fs::read_to_string(pid_file).ok()?;
    Some(Pid::from_raw(text.trim().parse().expect("recorded pid")))
}

/// Waits until a fixture recorded a pid with [`record_pid_sh`], failing with
/// a clear message after [`OBSERVE_DEADLINE`].
fn wait_for_pid(pid_file: &Path) -> Pid {
    poll_until(|| read_recorded_pid(pid_file)).unwrap_or_else(|| {
        panic!(
            "the fixture did not record a pid in {} within {OBSERVE_DEADLINE:?}",
            pid_file.display()
        )
    })
}

/// The `/proc/<pid>/stat` fields after `comm` (`state ppid pgrp ...`); `comm`
/// may contain spaces. `None` once the pid is gone.
fn proc_stat_after_comm(pid: Pid) -> Option<String> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    Some(stat.rsplit_once(')')?.1.trim_start().to_string())
}

/// Whether `pid` is gone or a zombie.
fn is_dead(pid: Pid) -> bool {
    proc_stat_after_comm(pid).is_none_or(|fields| fields.starts_with('Z'))
}

/// Whether `pid` is gone or a zombie within [`OBSERVE_DEADLINE`].
fn becomes_dead(pid: Pid) -> bool {
    poll_until(|| is_dead(pid).then_some(())).is_some()
}

/// Kills the `sleep` whose pid a fixture recorded in the given file when the
/// test ends, also on panic, so a failing test never leaks it. The pid is only
/// signalled while it still names a `sleep` process, never a reused pid.
struct RecordedSleepCleanup(PathBuf);

impl Drop for RecordedSleepCleanup {
    fn drop(&mut self) {
        let Some(pid) = fs::read_to_string(&self.0)
            .ok()
            .and_then(|text| text.trim().parse().ok())
            .map(Pid::from_raw)
        else {
            return;
        };
        let is_sleep = fs::read(format!("/proc/{pid}/cmdline")).is_ok_and(|cmdline| {
            cmdline
                .split(|byte| *byte == 0)
                .any(|arg| arg.ends_with(b"sleep"))
        });
        if is_sleep {
            let _ = kill(pid, Signal::SIGKILL);
        }
    }
}

/// Create a fake Proton build in `dir` (launcher script plus executable
/// `files/bin/wine` and `wineserver`) and return the launcher path.
fn fake_proton(dir: &Path) -> String {
    let root = dir.join("Proton - Fake");
    let bin = root.join("files/bin");
    fs::create_dir_all(&bin).unwrap();
    make_fake_binary(&bin, "wine", "#!/bin/sh\nexit 0\n");
    make_fake_binary(&bin, "wineserver", "#!/bin/sh\nexit 0\n");
    make_fake_binary(&root, "proton", "#!/bin/sh\nexit 0\n")
}

fn write_registry_fixture(prefix: &Path, body: &str) {
    fs::create_dir_all(prefix).unwrap();
    fs::write(
        prefix.join("system.reg"),
        format!(
            "WINE REGISTRY Version 2\n\n[Software\\\\Microsoft\\\\Windows NT\\\\CurrentVersion] 123\n{body}\n\n[System\\\\CurrentControlSet] 124\n"
        ),
    )
    .unwrap();
}

fn make_install_restore_binary(
    dir: &Path,
    captured_calls: &Path,
    install_exit: i32,
    restore_exit: i32,
    restore_delay_secs: u64,
    update_registry_on_restore: bool,
) -> String {
    let restore_registry = if update_registry_on_restore {
        r#"printf '%s\n' 'WINE REGISTRY Version 2' '' '[Software\\Microsoft\\Windows NT\\CurrentVersion] 123' '"CurrentBuild"="19045"' '"CurrentVersion"="6.3"' '"ProductName"="Microsoft Windows 10"' > "$WINEPREFIX/system.reg""#
    } else {
        ":"
    };
    make_fake_binary(
        dir,
        "winetricks",
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nif [ \"$2\" = \"dotnet48\" ]; then exit {install_exit}; fi\nif [ \"$2\" = \"win10\" ]; then /bin/sleep {restore_delay_secs}; {restore_registry}; exit {restore_exit}; fi\nexit 0\n",
            captured_calls.display()
        ),
    )
}
