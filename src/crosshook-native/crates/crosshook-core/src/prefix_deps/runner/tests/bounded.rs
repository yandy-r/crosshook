//! S-2: restore and check children lead their own process group; a timeout
//! kills the whole group, and a descendant holding the output pipes after the
//! tool exited cannot hang the run.

use std::fs;
use std::path::Path;
use std::time::Duration;

use tempfile::tempdir;

use super::{
    becomes_dead, fake_proton, is_dead, make_fake_binary, pin_path_sh, record_pid_sh, wait_for_pid,
    write_registry_fixture, RecordedSleepCleanup,
};
use crate::prefix_deps::runner::bounded::Limits;
use crate::prefix_deps::runner::check::{build_check_command_with, run_check};
use crate::prefix_deps::runner::restore::restore_prefix_windows_version_with_limits;
use crate::prefix_deps::{
    PrefixDepsError, PrefixDepsTool, PrefixVersionRestorePlan, PrefixVersionRestoreState,
};

/// Upper bound so a regression fails instead of hanging the suite.
const HANG_GUARD: Duration = Duration::from_secs(20);
const SHORT_DRAIN: Duration = Duration::from_millis(100);
/// The timeout under test in the timeout tests. The fixture records its
/// grandchild within milliseconds; this only has to outlast that, also on a
/// loaded CI runner, because the clock starts at spawn.
const SHORT_TIMEOUT: Duration = Duration::from_secs(5);

const WIN10: &str = "\"CurrentBuild\"=\"19045\"\n\"ProductName\"=\"Microsoft Windows 10\"";

/// A script that backgrounds `sleep 300` with `stream` (1 or 2) still
/// attached, records its pid in `pid_file`, prints `stdout`, then exits 0 or
/// (with `hang`) waits for the grandchild.
///
/// The pid is recorded (atomically, see [`record_pid_sh`]) before anything is
/// printed, so it exists once the tool's output was read. `PATH` is fixed
/// because other tests swap the process-wide one, which would make `sleep`
/// unresolvable.
fn pipe_holding_tool(dir: &Path, pid_file: &Path, stream: u8, stdout: &str, hang: bool) -> String {
    let other = if stream == 1 { 2 } else { 1 };
    let tail = if hang { "wait" } else { "exit 0" };
    let pin_path = pin_path_sh();
    let record = record_pid_sh("$!", pid_file);
    make_fake_binary(
        dir,
        "pipe-holder",
        &format!(
            "#!/bin/sh\n{pin_path}\nsleep 300 {other}>/dev/null &\n{record}\necho '{stdout}'\n{tail}\n"
        ),
    )
}

fn plan(binary: String, prefix: &Path) -> PrefixVersionRestorePlan {
    PrefixVersionRestorePlan {
        binary_path: binary,
        prefix_path: prefix.to_string_lossy().into_owned(),
        tool_type: PrefixDepsTool::Winetricks,
        steam_app_id: None,
        restore_verb: "win10".to_string(),
        proton_path: Some(fake_proton(prefix)),
    }
}

#[tokio::test]
async fn restore_returns_when_a_descendant_holds_stderr_after_exit() {
    let tmp = tempdir().unwrap();
    let pfx = tmp.path().join("pfx");
    write_registry_fixture(&pfx, WIN10);
    let pid_file = tmp.path().join("grandchild.pid");
    let _cleanup = RecordedSleepCleanup(pid_file.clone());
    let binary = pipe_holding_tool(tmp.path(), &pid_file, 2, "", false);

    let outcome = tokio::time::timeout(
        HANG_GUARD,
        restore_prefix_windows_version_with_limits(
            &plan(binary, tmp.path()),
            Limits {
                timeout: HANG_GUARD,
                drain_grace: SHORT_DRAIN,
            },
        ),
    )
    .await
    .expect("the restore must not wait for the pipe holder");

    assert_eq!(
        outcome.state,
        PrefixVersionRestoreState::Succeeded,
        "{outcome:?}"
    );
    let grandchild = wait_for_pid(&pid_file);
    assert!(
        !is_dead(grandchild),
        "the grandchild must still hold stderr when the restore returns"
    );
}

#[tokio::test]
async fn restore_timeout_kills_the_whole_process_group() {
    let tmp = tempdir().unwrap();
    let pfx = tmp.path().join("pfx");
    write_registry_fixture(&pfx, WIN10);
    let pid_file = tmp.path().join("grandchild.pid");
    let _cleanup = RecordedSleepCleanup(pid_file.clone());
    let binary = pipe_holding_tool(tmp.path(), &pid_file, 2, "", true);

    let outcome = restore_prefix_windows_version_with_limits(
        &plan(binary, tmp.path()),
        Limits {
            timeout: SHORT_TIMEOUT,
            drain_grace: SHORT_DRAIN,
        },
    )
    .await;

    assert_eq!(
        outcome.state,
        PrefixVersionRestoreState::Failed,
        "{outcome:?}"
    );
    assert!(
        outcome
            .error
            .as_deref()
            .is_some_and(|error| error.contains("timed out")),
        "{outcome:?}"
    );
    let grandchild = wait_for_pid(&pid_file);
    assert!(
        becomes_dead(grandchild),
        "the restore's grandchild survived the timeout"
    );
}

#[tokio::test]
async fn check_returns_when_a_descendant_holds_stdout_after_exit() {
    let tmp = tempdir().unwrap();
    fs::create_dir_all(tmp.path().join("pfx")).unwrap();
    let pid_file = tmp.path().join("grandchild.pid");
    let _cleanup = RecordedSleepCleanup(pid_file.clone());
    let binary = pipe_holding_tool(tmp.path(), &pid_file, 1, "vcrun2019 dotnet48", false);
    let command = build_check_command_with(
        &binary,
        tmp.path().to_str().unwrap(),
        PrefixDepsTool::Winetricks,
        None,
        Some(&fake_proton(tmp.path())),
        None,
        false,
    )
    .unwrap();

    let result = tokio::time::timeout(
        HANG_GUARD,
        run_check(
            command,
            Limits {
                timeout: HANG_GUARD,
                drain_grace: SHORT_DRAIN,
            },
        ),
    )
    .await
    .expect("the check must not wait for the pipe holder");

    assert_eq!(
        result.expect("the check succeeds"),
        vec!["vcrun2019", "dotnet48"]
    );
    let grandchild = wait_for_pid(&pid_file);
    assert!(
        !is_dead(grandchild),
        "the grandchild must still hold stdout when the check returns"
    );
}

#[tokio::test]
async fn check_timeout_kills_the_whole_process_group() {
    let tmp = tempdir().unwrap();
    fs::create_dir_all(tmp.path().join("pfx")).unwrap();
    let pid_file = tmp.path().join("grandchild.pid");
    let _cleanup = RecordedSleepCleanup(pid_file.clone());
    let binary = pipe_holding_tool(tmp.path(), &pid_file, 1, "", true);
    let command = build_check_command_with(
        &binary,
        tmp.path().to_str().unwrap(),
        PrefixDepsTool::Winetricks,
        None,
        Some(&fake_proton(tmp.path())),
        None,
        false,
    )
    .unwrap();

    let result = run_check(
        command,
        Limits {
            timeout: SHORT_TIMEOUT,
            drain_grace: SHORT_DRAIN,
        },
    )
    .await;

    assert!(
        matches!(result, Err(PrefixDepsError::Timeout { .. })),
        "{result:?}"
    );
    let grandchild = wait_for_pid(&pid_file);
    assert!(
        becomes_dead(grandchild),
        "the check's grandchild survived the timeout"
    );
}

/// YAN-2521: the check and restore children get the variables a UI shell
/// changed on its own process back before spawn.
#[tokio::test]
async fn bounded_runs_apply_the_installed_inherited_env_restore() {
    use crate::platform::inherited_env::test_probe;
    use crate::prefix_deps::runner::bounded::run_bounded;
    use std::process::Stdio;

    test_probe::install_probe();
    let mut command = tokio::process::Command::new("/bin/sh");
    command
        .arg("-c")
        .arg(format!("printf '%s' \"${}\"", test_probe::KEY))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let output = tokio::time::timeout(
        HANG_GUARD,
        run_bounded(
            command,
            Limits {
                timeout: HANG_GUARD,
                drain_grace: SHORT_DRAIN,
            },
        ),
    )
    .await
    .expect("bounded run finished")
    .expect("bounded run succeeded");
    assert!(output.status.success());
    assert_eq!(output.stdout, test_probe::VALUE.as_bytes());
}

/// YAN-2846: a check whose Proton Wine cannot start reports the fixed hint,
/// never its raw output or paths.
#[tokio::test]
async fn a_failed_check_reports_a_fixed_hint() {
    let tmp = tempdir().unwrap();
    fs::create_dir_all(tmp.path().join("pfx")).unwrap();
    let binary = make_fake_binary(
        tmp.path(),
        "failing-tool",
        "#!/bin/sh\necho '/home/someone/Proton/files/bin/wine: cannot execute: required file not found' >&2\nexit 126\n",
    );
    let command = build_check_command_with(
        &binary,
        tmp.path().to_str().unwrap(),
        PrefixDepsTool::Winetricks,
        None,
        Some(&fake_proton(tmp.path())),
        None,
        false,
    )
    .unwrap();

    let error = run_check(
        command,
        Limits {
            timeout: HANG_GUARD,
            drain_grace: SHORT_DRAIN,
        },
    )
    .await
    .unwrap_err();

    let text = error.to_string();
    assert_eq!(
        text,
        format!(
            "process failed (exit code 126): {}",
            crate::prefix_deps::runner::MSG_HINT_WINE_CANNOT_START
        )
    );
    assert!(!text.contains("/home/"), "{text}");
}
