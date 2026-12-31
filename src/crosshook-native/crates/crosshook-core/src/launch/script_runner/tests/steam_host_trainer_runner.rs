//! Runs `steam-host-trainer-runner.sh` end to end, in Flatpak and native mode,
//! against stubbed `flatpak-spawn`, `gamescope` and Proton commands, and checks the
//! exit status, the helper log and the gamescope-to-direct-Proton retry.

use std::path::{Path, PathBuf};
use std::process::Command;

use super::support::write_executable_file_with_contents;

/// Drops the `flatpak-spawn` options and runs the command with only the
/// forwarded variables when `--clear-env` was passed, as the host would.
const FLATPAK_SPAWN_STUB: &str = r#"
clear=0; directory=.; vars=()
while [[ "${1:-}" == --* ]]; do
  case "$1" in
    --clear-env) clear=1 ;;
    --directory=*) directory="${1#--directory=}" ;;
    --env=*) vars+=("${1#--env=}") ;;
  esac
  shift
done
cd "$directory" || exit 97
if ((clear)); then exec env -i "${vars[@]}" "$@"; fi
exec "$@"
"#;

struct RunResult {
    exit_code: Option<i32>,
    log: String,
    /// One line per stubbed trainer command, in order.
    calls: Vec<String>,
    leftover_env_files: usize,
}

struct RunnerFixture {
    dir: tempfile::TempDir,
}

impl RunnerFixture {
    fn new(gamescope_exit: i32, proton_exit: i32) -> Self {
        let fixture = Self {
            dir: tempfile::tempdir().expect("temp dir"),
        };
        for name in ["bin", "home", "compat/pfx", "steam", "trainers"] {
            std::fs::create_dir_all(fixture.path(name)).expect("fixture directory");
        }
        for name in ["trainers/trainer.exe", "helper.log", "calls"] {
            std::fs::write(fixture.path(name), "").expect("fixture file");
        }
        let calls = fixture.path("calls");
        let calls = calls.display();
        write_stub(&fixture.path("bin/flatpak-spawn"), FLATPAK_SPAWN_STUB);
        write_stub(
            &fixture.path("bin/gamescope"),
            &format!("echo \"gamescope ${{TRAINER_OPTION:-unset}}\" >>'{calls}'\nexit {gamescope_exit}\n"),
        );
        write_stub(
            &fixture.path("proton"),
            &format!(
                "echo \"proton ${{TRAINER_OPTION:-unset}}\" >>'{calls}'\nexit {proton_exit}\n"
            ),
        );
        fixture
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn run(&self, gamescope: bool, custom_env: bool) -> RunResult {
        self.run_with(true, gamescope, custom_env)
    }

    fn run_with(&self, flatpak: bool, gamescope: bool, custom_env: bool) -> RunResult {
        let script = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../runtime-helpers/steam-host-trainer-runner.sh");
        let trainer = self.path("trainers/trainer.exe");
        let mut command = Command::new("bash");
        command
            .arg(script)
            .arg("--compatdata")
            .arg(self.path("compat"))
            .arg("--proton")
            .arg(self.path("proton"))
            .arg("--steam-client")
            .arg(self.path("steam"))
            .arg("--trainer-host-path")
            .arg(&trainer)
            .arg("--log-file")
            .arg(self.path("helper.log"))
            .env_clear()
            .env("HOME", self.path("home"))
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.path("bin").display()),
            );
        if flatpak {
            command.env("FLATPAK_ID", "dev.crosshook.CrossHook");
        }
        if gamescope {
            command.args(["--gamescope-enabled", "--gamescope-arg", "-f"]);
        }
        if custom_env {
            command
                .env("CROSSHOOK_TRAINER_CUSTOM_ENV_KEYS", "TRAINER_OPTION")
                .env("TRAINER_OPTION", "two words");
        }

        let status = command.status().expect("run trainer helper");
        let read = |name| std::fs::read_to_string(self.path(name)).expect("read fixture file");
        RunResult {
            exit_code: status.code(),
            log: read("helper.log"),
            calls: read("calls").lines().map(str::to_owned).collect(),
            leftover_env_files: std::fs::read_dir(self.path("home/.cache/crosshook"))
                .map_or(0, Iterator::count),
        }
    }
}

fn write_stub(path: &Path, body: &str) {
    let contents = format!("#!/usr/bin/env bash\n{body}");
    write_executable_file_with_contents(path, contents.as_bytes());
}

#[test]
fn flatpak_trainer_failure_is_returned_and_logged_with_custom_env() {
    let result = RunnerFixture::new(0, 5).run(false, true);

    assert_eq!(result.exit_code, Some(5), "{}", result.log);
    assert_eq!(result.calls, ["proton two words"]);
    assert!(result.log.contains("Trainer proton run exited with code 5"));
    assert!(!result.log.contains("exited successfully"));
    assert_eq!(result.leftover_env_files, 0);
}

#[test]
fn flatpak_gamescope_failure_retries_direct_proton_with_custom_env() {
    let result = RunnerFixture::new(7, 0).run(true, true);

    assert_eq!(
        result.calls,
        ["gamescope two words", "proton two words"],
        "{}",
        result.log
    );
    assert_eq!(result.exit_code, Some(0));
    assert!(result
        .log
        .contains("gamescope trainer launch failed (exit 7); retrying direct proton"));
    assert_eq!(result.leftover_env_files, 0);
}

#[test]
fn flatpak_retry_failure_returns_the_direct_proton_status_with_custom_env() {
    let result = RunnerFixture::new(7, 5).run(true, true);

    assert_eq!(result.exit_code, Some(5), "{}", result.log);
    assert_eq!(result.calls, ["gamescope two words", "proton two words"]);
}

#[test]
fn flatpak_trainer_success_does_not_retry_with_custom_env() {
    let result = RunnerFixture::new(0, 5).run(true, true);

    assert_eq!(result.exit_code, Some(0), "{}", result.log);
    assert_eq!(result.calls, ["gamescope two words"]);
    assert_eq!(result.leftover_env_files, 0);
}

#[test]
fn flatpak_gamescope_failure_retries_direct_proton_without_custom_env() {
    let result = RunnerFixture::new(7, 5).run(true, false);

    assert_eq!(result.exit_code, Some(5), "{}", result.log);
    assert_eq!(result.calls, ["gamescope unset", "proton unset"]);
}

#[test]
fn native_trainer_exit_status_is_returned() {
    let result = RunnerFixture::new(0, 5).run_with(false, false, false);

    assert_eq!(result.exit_code, Some(5), "{}", result.log);
    assert_eq!(result.calls, ["proton unset"]);
    assert!(result.log.contains("Trainer proton run exited with code 5"));
}

#[test]
fn native_gamescope_failure_retries_direct_proton() {
    let result = RunnerFixture::new(7, 0).run_with(false, true, false);

    assert_eq!(result.exit_code, Some(0), "{}", result.log);
    assert_eq!(result.calls, ["gamescope unset", "proton unset"]);
}
