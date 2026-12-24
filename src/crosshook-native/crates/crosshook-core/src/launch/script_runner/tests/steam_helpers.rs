use super::support::steam_request;
use crate::launch::script_runner::build_helper_command;
use crate::launch::script_runner::steam_helpers::build_helper_command_with;

#[test]
fn helper_command_includes_expected_script_arguments() {
    let temp_dir = tempfile::tempdir().expect("temp dir");
    let script_path = temp_dir.path().join("script.sh");
    let log_path = temp_dir.path().join("log.txt");
    let request = steam_request();

    let command = build_helper_command(&request, &script_path, &log_path).expect("helper command");
    let args = command
        .as_std()
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect::<Vec<_>>();

    assert_eq!(
        args,
        vec![
            script_path.to_string_lossy().into_owned(),
            "--appid".to_string(),
            "12345".to_string(),
            "--compatdata".to_string(),
            "/tmp/compat".to_string(),
            "--proton".to_string(),
            "/tmp/proton".to_string(),
            "--steam-client".to_string(),
            "/tmp/steam".to_string(),
            "--game-exe-name".to_string(),
            "game.exe".to_string(),
            "--trainer-path".to_string(),
            "/trainers/trainer.exe".to_string(),
            "--trainer-host-path".to_string(),
            "/trainers/trainer.exe".to_string(),
            "--trainer-loading-mode".to_string(),
            "source_directory".to_string(),
            "--log-file".to_string(),
            log_path.to_string_lossy().into_owned(),
            "--game-startup-delay-seconds".to_string(),
            "30".to_string(),
            "--game-timeout-seconds".to_string(),
            "90".to_string(),
            "--trainer-timeout-seconds".to_string(),
            "10".to_string(),
            "--game-only".to_string(),
        ]
    );
}

#[test]
fn helper_command_includes_working_directory_when_configured() {
    let temp_dir = tempfile::tempdir().expect("temp dir");
    let script_path = temp_dir.path().join("steam-launch-helper.sh");
    let log_path = temp_dir.path().join("helper.log");
    let mut request = steam_request();
    request.runtime.working_directory = "/games/example".to_string();

    let command = build_helper_command(&request, &script_path, &log_path).expect("helper command");
    let args = command
        .as_std()
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect::<Vec<_>>();

    assert!(args.contains(&"--working-directory".to_string()));
    assert!(args.contains(&"/games/example".to_string()));
}

#[test]
fn helper_command_includes_trainer_gamescope_when_configured() {
    let temp_dir = tempfile::tempdir().expect("temp dir");
    let script_path = temp_dir.path().join("steam-launch-helper.sh");
    let log_path = temp_dir.path().join("helper.log");
    let mut request = steam_request();
    request.launch_game_only = false;
    request.trainer_gamescope = Some(crate::profile::GamescopeConfig {
        enabled: true,
        allow_nested: true,
        fullscreen: true,
        ..Default::default()
    });

    let command = build_helper_command(&request, &script_path, &log_path).expect("helper command");
    let args = command
        .as_std()
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect::<Vec<_>>();

    assert!(args.contains(&"--gamescope-enabled".to_string()));
    assert!(args.contains(&"--gamescope-allow-nested".to_string()));
    assert!(args.contains(&"--gamescope-arg".to_string()));
    assert!(args.contains(&"-f".to_string()));
}

/// The Steam helper scripts must refuse a missing, symlinked or non-regular
/// log file before writing to it. Each script's guard line is run on its own,
/// with `fail` stubbed to exit 3.
#[test]
fn helper_script_log_guards_refuse_missing_symlinked_and_non_regular_files() {
    let helpers = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../runtime-helpers");
    for script in ["steam-launch-helper.sh", "steam-host-trainer-runner.sh"] {
        let text = std::fs::read_to_string(helpers.join(script)).expect("read helper script");
        let guard = text
            .lines()
            .find(|line| line.contains("Log file missing or unsafe."))
            .unwrap_or_else(|| panic!("{script} has no log guard"));
        let run = |log_file: &std::path::Path| {
            std::process::Command::new("bash")
                .arg("-c")
                .arg(format!(
                    "fail() {{ exit 3; }}; log_file=\"$1\"; {guard}; exit 0"
                ))
                .arg("bash")
                .arg(log_file)
                .status()
                .expect("run guard")
                .code()
        };

        let dir = tempfile::tempdir().expect("temp dir");
        let log = dir.path().join("run.log");
        assert_eq!(run(&log), Some(3), "{script}: missing file");

        std::fs::write(&log, "").expect("create log");
        assert_eq!(run(&log), Some(0), "{script}: regular owned file");

        let link = dir.path().join("link.log");
        std::os::unix::fs::symlink(&log, &link).expect("symlink");
        assert_eq!(run(&link), Some(3), "{script}: symlink");

        assert_eq!(run(dir.path()), Some(3), "{script}: directory");
    }
}

/// Both Steam helpers source `steam-helper-common.sh` from their own
/// directory: its `fail` reports an unknown argument with each helper's own
/// log prefix, and a helper copied without the library stops before parsing
/// arguments.
#[test]
fn steam_helpers_source_the_shared_library_from_their_directory() {
    let helpers = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../runtime-helpers");
    let run = |script: &std::path::Path| {
        std::process::Command::new("bash")
            .arg(script)
            .arg("--bogus")
            .env_remove("FLATPAK_ID")
            .output()
            .expect("run helper")
    };
    for (script, prefix) in [
        ("steam-launch-helper.sh", "[steam-helper]"),
        ("steam-host-trainer-runner.sh", "[steam-trainer-runner]"),
    ] {
        let output = run(&helpers.join(script));
        assert_eq!(output.status.code(), Some(1), "{script}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains(&format!("{prefix} Unknown argument: --bogus")),
            "{script}: {stderr}"
        );

        let lone = tempfile::tempdir().expect("temp dir");
        std::fs::copy(helpers.join(script), lone.path().join(script)).expect("copy helper");
        let output = run(&lone.path().join(script));
        assert_ne!(output.status.code(), Some(0), "{script} without library");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("steam-helper-common.sh") && !stderr.contains("Unknown argument"),
            "{script} without library: {stderr}"
        );
    }
}

/// Under Flatpak a network-isolated launch runs the helper on the host, which
/// cannot see `/app`: the staged copy is what `unshare` gets, and no argument,
/// environment value or `PATH` entry names a sandbox path.
#[test]
fn flatpak_network_isolation_passes_no_app_path_to_the_host() {
    let bundled = std::path::Path::new("/app/resources/steam-launch-helper.sh");
    let staged = "/run/user/1000/app/dev.crosshook.CrossHook/crosshook/runtime-helpers/steam-launch-helper.sh";
    let log_path = std::path::Path::new("/run/user/1000/app/dev.crosshook.CrossHook/logs/a.log");
    let mut request = steam_request();
    request.launch_game_only = false;
    request.network_isolation = true;

    let command = build_helper_command_with(&request, bundled, log_path, true, true, |script| {
        assert_eq!(script, bundled);
        Ok(staged.into())
    })
    .expect("helper command");

    assert_eq!(command.as_std().get_program(), "flatpak-spawn");
    let args: Vec<String> = command
        .as_std()
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let unshare = args
        .iter()
        .position(|arg| arg == "unshare")
        .expect("unshare");
    assert_eq!(
        args[unshare..unshare + 4],
        ["unshare", "--net", "/bin/bash", staged]
    );
    for arg in &args {
        assert!(
            !arg.split(['=', ':'])
                .any(|part| std::path::Path::new(part).starts_with("/app")),
            "sandbox path in {arg}"
        );
    }
}

/// A launch never falls back to an unisolated or sandbox-only helper when the
/// host copy cannot be made.
#[test]
fn flatpak_network_isolation_fails_when_the_helper_cannot_be_staged() {
    let mut request = steam_request();
    request.launch_game_only = false;
    request.network_isolation = true;
    let error = build_helper_command_with(
        &request,
        std::path::Path::new("/app/resources/steam-launch-helper.sh"),
        std::path::Path::new("/tmp/a.log"),
        true,
        true,
        |_| Err(std::io::Error::other("no host copy")),
    )
    .expect_err("staging failure");
    assert_eq!(error.to_string(), "no host copy");
}

/// Without network isolation the helper runs inside the sandbox from its
/// bundled path, so nothing is staged.
#[test]
fn flatpak_without_network_isolation_runs_the_bundled_helper_in_the_sandbox() {
    let bundled = std::path::Path::new("/app/resources/steam-launch-helper.sh");
    let command = build_helper_command_with(
        &steam_request(),
        bundled,
        std::path::Path::new("/tmp/a.log"),
        true,
        false,
        |_| panic!("staged without network isolation"),
    )
    .expect("helper command");
    assert_eq!(command.as_std().get_program(), "/bin/bash");
    assert_eq!(
        command.as_std().get_args().next(),
        Some(bundled.as_os_str())
    );
}
