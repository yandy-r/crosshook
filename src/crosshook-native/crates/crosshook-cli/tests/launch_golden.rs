//! CLI output compatibility.
//!
//! The cases drive the CLI through its real binary with isolated child
//! environments and stub executables. Fixtures are frozen: a mismatch is a
//! regression, never a reason to regenerate them. The only change since the
//! baseline is the move onto the launch service (YAN-837): `proton_run` and
//! native output reaches stdout and its diagnosis (N1, N2, P1) and the launched process's status
//! is the exit code (N2, N3, S2). D2's `proton_run` environment also lists the
//! profile's Steam app ID as `SteamAppId`/`SteamGameId`/`STEAM_COMPAT_APP_ID`
//! (YAN-2828), and its command starts the game with Proton's `waitforexitandrun`
//! verb, the one Steam and umu use and the only one protonfixes run under
//! (YAN-2841). D2's environment no longer lists `PROTON_VERB`: direct Proton
//! takes the verb as that argument, and only umu-run gets it as a variable
//! (YAN-2860). D4's Steam game preview lists no `cleared_variables` (and no
//! `[cleared_variables]` display section): the Steam helper that launches the
//! game removes no inherited variable; only the trainer builder does
//! (YAN-2864). Only the temporary root and D4's two timestamp
//! representations are masked. Every started launch writes one history row.
//! Repeat launches and Gamescope teardown are checked separately below.

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use crosshook_core::metadata::{
    ConfigRevisionSource, MetadataStore, SyncSource, MAX_CONFIG_REVISIONS_PER_PROFILE,
};
use crosshook_core::profile::GameProfile;
use serde_json::Value;

const CASES: &[&str] = &[
    "d1", "d2", "d3", "d4", "e1", "e2", "e3", "s1", "s2", "s3", "s4", "n1", "n2", "n3", "p1",
];

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/launch")
}

fn executable(path: &Path, script: &str) {
    fs::write(path, script).expect("write stub executable");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("chmod stub executable");
}

fn prepare(root: &Path, case: &str) {
    for dir in [
        "home/.config",
        "home/.local/share",
        "run",
        "bin",
        "profiles",
        "prefix",
        "steam/steamapps/compatdata/123/pfx",
        "scripts",
    ] {
        fs::create_dir_all(root.join(dir)).expect("create isolated directory");
    }
    // `--profile-dir` names the configured directory, so launches record.
    fs::create_dir_all(root.join("home/.config/crosshook")).expect("create config directory");
    symlink(
        root.join("profiles"),
        root.join("home/.config/crosshook/profiles"),
    )
    .expect("link configured profiles directory");
    fs::set_permissions(root.join("run"), fs::Permissions::from_mode(0o700))
        .expect("chmod fake runtime dir");
    executable(
        &root.join("proton"),
        "#!/bin/sh\nprintf 'proton output\\n'\nexit 0\n",
    );
    executable(&root.join("steam/steam.sh"), "#!/bin/sh\nexit 0\n");
    executable(
        &root.join("game.sh"),
        match case {
            "n2" => "#!/bin/sh\nprintf 'Permission denied\\n'\nexit 3\n",
            "n3" => "#!/bin/sh\nkill -9 $$\n",
            _ => "#!/bin/sh\nprintf 'native output\\n'\nexit 0\n",
        },
    );
    fs::write(root.join("Game.exe"), b"golden game").expect("write game placeholder");
    fs::write(root.join("Trainer.exe"), b"golden trainer").expect("write trainer placeholder");
    let helper = root.join("scripts/steam-launch-helper.sh");
    if case == "s4" {
        // No helper in the named directory.
    } else if case == "s3" {
        fs::create_dir(&helper).expect("non-regular helper fixture");
    } else {
        let result = if case == "s2" {
            "exit 3\n"
        } else {
            "printf '[steam-helper] Steam is not running\\n' >>\"$log_file\"\n: >\"$0.done\"\nexit 0\n"
        };
        executable(
            &helper,
            &format!(
                "#!/bin/sh\nlog_file=\nwhile [ \"$#\" -gt 0 ]; do\n  if [ \"$1\" = --log-file ]; then\n    log_file=$2\n    shift 2\n  else\n    shift\n  fi\ndone\n{result}"
            ),
        );
    }
    if case != "e1" && case != "e3" {
        let profile = fs::read_to_string(fixtures().join(format!("{case}.toml")))
            .expect("read profile fixture")
            .replace("@ROOT@", root.to_str().expect("UTF-8 temp root"));
        fs::write(root.join(format!("profiles/{case}.toml")), profile).expect("install profile");
    }
}

fn command(root: &Path, case: &str) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_crosshook"));
    command
        .env_clear()
        .current_dir(root)
        .env("HOME", root.join("home"))
        .env("XDG_CONFIG_HOME", root.join("home/.config"))
        .env("XDG_DATA_HOME", root.join("home/.local/share"))
        .env("XDG_RUNTIME_DIR", root.join("run"))
        .env("PATH", format!("{}/bin:/usr/bin:/bin", root.display()))
        .env("USER", "tester")
        .env("LOGNAME", "tester")
        .env("SHELL", "/bin/bash")
        .env("DISPLAY", ":99")
        .env("WAYLAND_DISPLAY", "wayland-test")
        .env(
            "DBUS_SESSION_BUS_ADDRESS",
            format!("unix:path={}/bus", root.display()),
        )
        .arg("launch")
        .arg("--profile-dir")
        .arg(root.join("profiles"));
    if case != "e3" {
        command
            .arg("--profile")
            .arg(if case == "e1" { "missing" } else { case });
    }
    if case.starts_with('d') {
        command.arg("--dry-run");
    }
    if case == "d4" {
        command.arg("--json");
    }
    if case.starts_with('s') {
        command.arg("--scripts-dir").arg(root.join("scripts"));
    }
    command
}

/// S1's helper succeeds. Give the real CLI a process to observe even when
/// the stub logs a diagnostic. Use a unique name so concurrent launches and
/// the Gamescope fixture cannot keep each other's watches alive.
fn steam_launch(root: &Path) -> Output {
    let name = root.file_name().unwrap().to_str().unwrap();
    let profile = root.join("profiles/s1.toml");
    let contents = fs::read_to_string(&profile)
        .unwrap()
        .replace("Game.exe", name);
    fs::write(profile, contents).unwrap();
    let game = root.join(name);
    executable(&game, "#!/bin/sh\nread line\nexit 0\n");
    let mut game = Command::new(game).stdin(Stdio::piped()).spawn().unwrap();

    let marker = root.join("scripts/steam-launch-helper.sh.done");
    let mut cli = command(root, "s1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while !marker.exists() && Instant::now() < deadline && cli.try_wait().unwrap().is_none() {
        std::thread::sleep(Duration::from_millis(20));
    }
    // Keep the game visible through handoff, then close stdin and reap it.
    std::thread::sleep(Duration::from_secs(2));
    let early_exit = cli.try_wait().unwrap();
    game.wait().unwrap();
    while cli.try_wait().unwrap().is_none() {
        if Instant::now() >= deadline {
            cli.kill().unwrap();
            cli.wait().unwrap();
            panic!("CLI did not finish after the game exited");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(marker.exists());
    fs::remove_file(marker).unwrap();
    assert!(early_exit.is_none(), "CLI exited with the helper");
    cli.wait_with_output().unwrap()
}

fn mask_json(stdout: &str) -> Value {
    let mut value: Value = serde_json::from_str(stdout).expect("D4 preview JSON");
    let timestamp = value["generated_at"]
        .as_str()
        .expect("preview timestamp")
        .to_owned();
    let display = value["display_text"]
        .as_str()
        .expect("preview display text");
    let timestamp_line = format!("generated_at = \"{timestamp}\"");
    assert!(
        display.contains(&timestamp_line),
        "display timestamp must be masked too"
    );
    value["display_text"] =
        Value::String(display.replace(&timestamp_line, "generated_at = \"@TIMESTAMP@\""));
    value["generated_at"] = Value::String("@TIMESTAMP@".to_owned());
    value
}

#[test]
fn launch_output_matches_frozen_baseline() {
    if Path::new("/.flatpak-info").exists() {
        eprintln!("CLI goldens require a non-Flatpak host");
        return;
    }
    for &case in CASES {
        let root = tempfile::tempdir().expect("isolated case root");
        prepare(root.path(), case);
        let output = if case == "s1" {
            steam_launch(root.path())
        } else {
            command(root.path(), case)
                .output()
                .expect("run CLI fixture")
        };
        let stdout = String::from_utf8(output.stdout)
            .expect("UTF-8 fixture stdout")
            .replace(root.path().to_str().unwrap(), "@ROOT@");
        let stderr = String::from_utf8(output.stderr)
            .expect("UTF-8 fixture stderr")
            .replace(root.path().to_str().unwrap(), "@ROOT@")
            // Depends on the host's free space.
            .split_inclusive('\n')
            .filter(|line| !line.starts_with("warning: Low disk space detected"))
            .collect::<String>();
        let code = format!(
            "{}\n",
            output.status.code().expect("CLI exited without signal")
        );
        let stdout = if case == "d4" {
            format!(
                "{}\n",
                serde_json::to_string_pretty(&mask_json(&stdout)).unwrap()
            )
        } else {
            stdout
        };
        for (extension, actual) in [("stdout", &stdout), ("stderr", &stderr), ("code", &code)] {
            let path = fixtures().join(format!("{case}.{extension}"));
            let expected = fs::read_to_string(&path).expect("read frozen fixture");
            if case == "d4" && extension == "stdout" {
                assert_eq!(
                    serde_json::from_str::<Value>(actual).unwrap(),
                    serde_json::from_str::<Value>(&expected).unwrap(),
                    "{case}.{extension}"
                );
                let json = fs::read_to_string(fixtures().join("d4.json")).unwrap();
                assert_eq!(
                    serde_json::from_str::<Value>(actual).unwrap(),
                    serde_json::from_str::<Value>(&json).unwrap(),
                    "d4.json"
                );
            } else {
                assert_eq!(actual, &expected, "{case}.{extension}");
            }
        }
        if case.starts_with(['d', 'e']) {
            assert!(
                !root.path().join("run/crosshook/logs").exists(),
                "{case}: nothing was launched, so no launch log exists"
            );
        }
        if case.starts_with(['s', 'n', 'p']) {
            let logs = root.path().join("run/crosshook/logs");
            let created: Vec<String> = fs::read_dir(&logs)
                .unwrap_or_else(|e| panic!("{case}: read log dir: {e}"))
                .map(|entry| entry.expect("log entry").file_name().into_string().unwrap())
                .collect();
            assert!(
                created
                    .iter()
                    .any(|name| name.starts_with(&format!("cli-{case}-")) && name.ends_with(".log")),
                "{case}: expected a cli-{case}-*.log under run/crosshook/logs, found {created:?}"
            );
            let path = root.path().join("home/.local/share/crosshook/metadata.db");
            assert!(
                path.is_file(),
                "{case}: CLI must initialize its metadata database"
            );
            let store = MetadataStore::with_path(&path).expect("open fixture metadata");
            let history = store
                .query_launch_history_for_profile(case, 100)
                .expect("query launch history");
            let rows: Vec<_> = history
                .iter()
                .map(|row| (row.exit_code, row.signal))
                .collect();
            let expected: &[(Option<i32>, Option<i32>)] = match case {
                // The helper was refused, so nothing was started.
                "s3" | "s4" => &[],
                "s2" | "n2" => &[(Some(3), None)],
                "n3" => &[(None, Some(9))],
                _ => &[(Some(0), None)],
            };
            assert_eq!(rows, expected, "{case}: launch history");
            assert!(
                history.iter().all(|row| row.finished_at.is_some()),
                "{case}: every history row is finished"
            );
        }
    }
}

#[test]
fn repeat_steam_launch_does_not_replay_or_diagnose_the_previous_log() {
    if Path::new("/.flatpak-info").exists() {
        return;
    }
    let root = tempfile::tempdir().expect("isolated case root");
    let root = root.path();
    prepare(root, "s1");

    let first = steam_launch(root);
    assert!(first.status.success(), "{first:?}");
    assert_eq!(first.stdout, b"[steam-helper] Steam is not running\n");
    assert!(String::from_utf8_lossy(&first.stderr).contains("Steam was not available"));

    executable(
        &root.join("scripts/steam-launch-helper.sh"),
        "#!/bin/sh\n: >\"$0.done\"\nexit 0\n",
    );
    let second = steam_launch(root);
    assert!(second.status.success(), "{second:?}");
    assert!(second.stdout.is_empty(), "{second:?}");
    assert!(!String::from_utf8_lossy(&second.stderr).contains("Steam was not available"));

    let logs = fs::read_dir(root.join("run/crosshook/logs")).expect("launch logs");
    assert_eq!(logs.count(), 2, "each launch has its own log");
}

#[test]
fn gamescope_watchdog_releases_the_cli_after_the_game_exits() {
    if Path::new("/.flatpak-info").exists() {
        return;
    }
    let root = tempfile::tempdir().expect("isolated case root");
    let root = root.path();
    prepare(root, "p1");
    let profile = root.join("profiles/p1.toml");
    let contents = fs::read_to_string(&profile).unwrap();
    fs::write(profile, contents + "\n[launch.gamescope]\nenabled = true\n").unwrap();
    // Linux exposes the script name as the process name the watchdog sees.
    // Keep the script alive across a poll, then exit before the compositor.
    executable(&root.join("Game.exe"), "#!/bin/sh\nsleep 4\nexit 0\n");
    executable(
        &root.join("proton"),
        "#!/bin/sh\nprintf 'fake proton started\n'\nexec \"$2\"\n",
    );
    executable(
        &root.join("bin/gamescope"),
        r#"#!/bin/sh
while [ "$1" != -- ]; do
    [ "$#" -gt 0 ] || exit 87
    shift
done
shift
printf 'fake gamescope started\n'
"$@" || exit 88
# Bound the test if the watchdog is absent, without simulating a clean exit.
sleep 20 &
wait
exit 86
"#,
    );

    let output = command(root, "p1").output().expect("run Gamescope launch");
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        output.stdout,
        b"fake gamescope started\nfake proton started\n"
    );
}

/// Registers `case` with one config revision in the metadata database, as the
/// GUI does for a saved profile.
fn register_profile(root: &Path, case: &str) -> (MetadataStore, String) {
    let database = root.join("home/.local/share/crosshook/metadata.db");
    fs::create_dir_all(database.parent().unwrap()).expect("create data dir");
    let store = MetadataStore::with_path(&database).expect("create metadata");
    store
        .observe_profile_write(
            case,
            &GameProfile::default(),
            &root.join(format!("profiles/{case}.toml")),
            SyncSource::AppWrite,
            None,
        )
        .expect("register profile");
    let profile_id = store.lookup_profile_id(case).unwrap().expect("profile id");
    let revision = store
        .insert_config_revision(
            &profile_id,
            case,
            ConfigRevisionSource::ManualSave,
            "hash-1",
            "toml = true",
            None,
            MAX_CONFIG_REVISIONS_PER_PROFILE,
        )
        .expect("insert revision");
    assert!(revision.is_some());
    (store, profile_id)
}

/// A launch of a profile the metadata database knows has the same effects as
/// a GUI launch: history, a version snapshot, the known-good tag, and the
/// profile's post-exit hooks have run by the time the CLI exits.
#[test]
fn launch_records_the_same_effects_as_the_gui() {
    if Path::new("/.flatpak-info").exists() {
        eprintln!("CLI goldens require a non-Flatpak host");
        return;
    }
    let case = "p1";
    let root = tempfile::tempdir().expect("isolated case root");
    let root = root.path();
    prepare(root, case);
    let profile_path = root.join("profiles/p1.toml");
    let marker = root.join("post-exit-ran");
    executable(
        &root.join("post-exit.sh"),
        &format!("#!/bin/sh\nsleep 0.2\n: >'{}'\n", marker.display()),
    );
    let profile = fs::read_to_string(&profile_path).expect("read profile")
        + &format!(
            "\n[[post_exit_hooks]]\nid = \"marker\"\nname = \"marker\"\npath = \"{}\"\nstage = \"post-exit\"\nenabled = true\n",
            root.join("post-exit.sh").display()
        );
    fs::write(&profile_path, &profile).expect("add post-exit hook");

    let (store, profile_id) = register_profile(root, case);

    let output = command(root, case).output().expect("run CLI");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(output.stdout, b"proton output\n");

    let history = store
        .query_launch_history_for_profile(case, 100)
        .expect("query launch history");
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].exit_code, Some(0));
    let snapshot = store
        .lookup_latest_version_snapshot(&profile_id)
        .expect("query version snapshot");
    assert!(snapshot.is_some(), "version snapshot recorded");
    let revisions = store
        .list_config_revisions(&profile_id, Some(1))
        .expect("list revisions");
    assert!(revisions[0].is_last_known_working, "known-good tag set");
    assert!(marker.is_file(), "post-exit hook ran before the CLI exited");
}

/// A profile from another directory may share its name with a configured one,
/// so its launch must not touch that profile's records.
#[test]
fn launch_from_another_profiles_directory_records_nothing() {
    if Path::new("/.flatpak-info").exists() {
        eprintln!("CLI goldens require a non-Flatpak host");
        return;
    }
    let root = tempfile::tempdir().expect("isolated case root");
    prepare(root.path(), "p1");
    // A registered `p1` in the configured directory, another one elsewhere.
    let configured = root.path().join("home/.config/crosshook/profiles");
    fs::remove_file(&configured).expect("unlink configured profiles directory");
    fs::create_dir(&configured).expect("create configured profiles directory");
    fs::copy(
        root.path().join("profiles/p1.toml"),
        configured.join("p1.toml"),
    )
    .expect("install configured profile");
    let (store, profile_id) = register_profile(root.path(), "p1");

    let output = command(root.path(), "p1").output().expect("run CLI");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(store
        .query_launch_history_for_profile("p1", 100)
        .expect("query launch history")
        .is_empty());
    assert!(store
        .lookup_latest_version_snapshot(&profile_id)
        .expect("query version snapshot")
        .is_none());
    let revisions = store
        .list_config_revisions(&profile_id, Some(1))
        .expect("list revisions");
    assert!(!revisions[0].is_last_known_working);
}

/// A helper that exists but fails the trust check is refused before it runs.
#[test]
fn launch_refuses_an_untrusted_explicit_helper() {
    if Path::new("/.flatpak-info").exists() {
        eprintln!("CLI goldens require a non-Flatpak host");
        return;
    }
    let root = tempfile::tempdir().expect("isolated case root");
    prepare(root.path(), "s1");
    let helper = root.path().join("scripts/steam-launch-helper.sh");
    fs::set_permissions(&helper, fs::Permissions::from_mode(0o777)).expect("chmod helper");

    let output = command(root.path(), "s1").output().expect("run CLI");
    assert_eq!(output.status.code(), Some(4), "{output:?}");
    assert_eq!(output.stdout, b"");
    let stderr = String::from_utf8(output.stderr).expect("UTF-8 stderr");
    assert!(
        stderr.contains("unable to resolve runtime helper"),
        "{stderr}"
    );
}
