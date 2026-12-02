use std::process::{Command as StdCommand, Stdio};

use super::super::host_display::{
    host_display_lookup_command, lookup_host_display, sanitize_display_value,
};

fn std_args(cmd: &StdCommand) -> Vec<String> {
    cmd.get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect()
}

fn local_sh(script: &str) -> StdCommand {
    let mut cmd = StdCommand::new("sh");
    cmd.arg("-c")
        .arg(script)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    cmd
}

#[test]
fn sanitize_accepts_x11_display_names() {
    for value in [
        ":0",
        ":1",
        ":0.0",
        ":12.3",
        "localhost:10.0",
        "my-host.lan:2",
    ] {
        assert_eq!(sanitize_display_value(value).as_deref(), Some(value));
    }
    assert_eq!(sanitize_display_value("  :0\n").as_deref(), Some(":0"));
}

#[test]
fn sanitize_rejects_empty_malformed_and_unsafe_values() {
    let too_long = format!("{}:0", "a".repeat(300));
    for value in [
        "",
        "   ",
        "\n",
        ":",
        "0",
        ":a",
        ":0.",
        ":0.x",
        "::0",
        "host:0:1",
        "unix/:0",
        ":0 --env=X=1",
        ":0\n--env=LD_PRELOAD=x",
        "h\u{1b}:0",
        too_long.as_str(),
    ] {
        assert_eq!(sanitize_display_value(value), None, "accepted {value:?}");
    }
}

#[test]
fn flatpak_lookup_runs_on_host_through_lifecycle_gateway_without_clear_env() {
    let cmd = host_display_lookup_command(true);
    assert_eq!(cmd.get_program(), "flatpak-spawn");
    let args = std_args(&cmd);
    assert_eq!(&args[..4], ["--host", "--watch-bus", "sh", "-c"]);
    assert_eq!(args.len(), 5);
    assert!(
        !args.iter().any(|arg| arg == "--clear-env"),
        "lookup must read the host session environment: {args:?}"
    );
}

#[test]
fn native_lookup_command_runs_sh_directly() {
    let cmd = host_display_lookup_command(false);
    assert_eq!(cmd.get_program(), "sh");
    assert_eq!(std_args(&cmd)[0], "-c");
}

#[test]
fn lookup_script_prints_session_display() {
    let mut cmd = host_display_lookup_command(false);
    cmd.env("DISPLAY", ":7");
    assert_eq!(lookup_host_display(cmd).as_deref(), Some(":7"));
}

#[test]
fn lookup_returns_trimmed_valid_output() {
    assert_eq!(
        lookup_host_display(local_sh("printf ':0\\n'")).as_deref(),
        Some(":0")
    );
}

#[test]
fn lookup_rejects_empty_invalid_or_failed_output() {
    assert_eq!(lookup_host_display(local_sh("printf ''")), None);
    assert_eq!(
        lookup_host_display(local_sh("printf 'not a display'")),
        None
    );
    assert_eq!(lookup_host_display(local_sh("printf ':0'; exit 1")), None);
}
