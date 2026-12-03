use std::cell::Cell;
use std::os::unix::net::UnixListener;
use std::process::{Command as StdCommand, Stdio};
use std::time::{Duration, Instant};

use super::super::host_display::{
    host_display_lookup_command, lookup_host_display, parse_lookup_output, resolve_cached,
    sanitize_display_value, sanitize_xauthority_path, HostDisplayCache, HostX11Display,
    X11Liveness, HOST_DISPLAY_RETRY_AFTER, PROC_NET_UNIX,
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

/// Liveness probe for cache tests that only exercise the lookup policy.
fn assume_live(_: &HostX11Display) -> X11Liveness {
    X11Liveness::Live
}

fn display(value: &str, xauthority: Option<&str>) -> HostX11Display {
    HostX11Display {
        display: value.to_string(),
        xauthority: xauthority.map(str::to_string),
    }
}

/// The lookup script run locally against `socket_dir` and the real
/// `/proc/net/unix` with a controlled env.
fn local_lookup(socket_dir: &str, envs: &[(&str, &str)]) -> Option<HostX11Display> {
    let mut cmd = host_display_lookup_command(false, socket_dir, PROC_NET_UNIX);
    cmd.env_remove("DISPLAY").env_remove("XAUTHORITY");
    for (key, value) in envs {
        cmd.env(key, value);
    }
    lookup_host_display(cmd)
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
fn sanitize_xauthority_requires_absolute_clean_path() {
    assert_eq!(
        sanitize_xauthority_path("/run/user/1000/.mutter-Xwaylandauth.ABC").as_deref(),
        Some("/run/user/1000/.mutter-Xwaylandauth.ABC")
    );
    let too_long = format!("/{}", "a".repeat(5000));
    for value in [
        "",
        "  ",
        "relative/xauth",
        "/tmp/a\u{7}b",
        too_long.as_str(),
    ] {
        assert_eq!(sanitize_xauthority_path(value), None, "accepted {value:?}");
    }
}

#[test]
fn parse_reads_display_and_optional_xauthority() {
    assert_eq!(
        parse_lookup_output(":0\n/home/u/.Xauthority\n"),
        Some(display(":0", Some("/home/u/.Xauthority")))
    );
    assert_eq!(parse_lookup_output(":1\n\n"), Some(display(":1", None)));
    assert_eq!(parse_lookup_output(":1"), Some(display(":1", None)));
    assert_eq!(
        parse_lookup_output(":0\nrelative\n"),
        Some(display(":0", None))
    );
    assert_eq!(parse_lookup_output("\n/home/u/.Xauthority\n"), None);
    assert_eq!(parse_lookup_output(""), None);
}

#[test]
fn flatpak_lookup_runs_on_host_through_lifecycle_gateway_without_clear_env() {
    let cmd = host_display_lookup_command(true, "/tmp/.X11-unix", "/proc/net/unix");
    assert_eq!(cmd.get_program(), "flatpak-spawn");
    let args = std_args(&cmd);
    assert_eq!(&args[..4], ["--host", "--watch-bus", "sh", "-c"]);
    assert_eq!(&args[5..], ["sh", "/tmp/.X11-unix", "/proc/net/unix"]);
    assert!(
        !args.iter().any(|arg| arg == "--clear-env"),
        "lookup must read the host session environment: {args:?}"
    );
}

#[test]
fn native_lookup_command_runs_sh_directly() {
    let cmd = host_display_lookup_command(false, "/tmp/.X11-unix", "/proc/net/unix");
    assert_eq!(cmd.get_program(), "sh");
    assert_eq!(std_args(&cmd)[0], "-c");
}

#[test]
fn script_prints_session_display_and_xauthority() {
    let sockets = tempfile::tempdir_in("/tmp").unwrap();
    let _live = UnixListener::bind(sockets.path().join("X7")).unwrap();
    let dir = sockets.path().to_str().unwrap();
    assert_eq!(
        local_lookup(
            dir,
            &[("DISPLAY", ":7"), ("XAUTHORITY", "/home/u/.Xauthority")]
        ),
        Some(display(":7", Some("/home/u/.Xauthority")))
    );
    assert_eq!(
        local_lookup(dir, &[("DISPLAY", ":7")]),
        Some(display(":7", None))
    );
}

#[test]
fn script_falls_back_to_owned_x_socket_without_session_display() {
    let sockets = tempfile::tempdir_in("/tmp").unwrap();
    let _listener = UnixListener::bind(sockets.path().join("X3")).unwrap();
    std::fs::write(sockets.path().join("X1"), b"not a socket").unwrap();
    assert_eq!(
        local_lookup(sockets.path().to_str().unwrap(), &[]),
        Some(display(":3", None))
    );
}

#[test]
fn script_fails_without_session_display_or_socket() {
    let empty = tempfile::tempdir().unwrap();
    assert_eq!(local_lookup(empty.path().to_str().unwrap(), &[]), None);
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

#[test]
fn lookup_times_out() {
    let started = Instant::now();
    assert_eq!(lookup_host_display(local_sh("exec sleep 10")), None);
    assert!(started.elapsed() < Duration::from_secs(8));
}

#[test]
fn cache_keeps_first_success_without_new_lookups() {
    let cache = HostDisplayCache::new();
    let now = Instant::now();
    assert_eq!(
        resolve_cached(&cache, now, assume_live, || Some(display(":0", None))),
        Some(display(":0", None))
    );
    assert_eq!(
        resolve_cached(&cache, now, assume_live, || panic!(
            "cached success must not look up again"
        )),
        Some(display(":0", None))
    );
}

#[test]
fn cache_backs_off_after_failure_then_retries() {
    let cache = HostDisplayCache::new();
    let start = Instant::now();
    let calls = Cell::new(0);
    let failing = || {
        calls.set(calls.get() + 1);
        None
    };
    assert_eq!(resolve_cached(&cache, start, assume_live, failing), None);
    assert_eq!(
        resolve_cached(&cache, start + Duration::from_secs(1), assume_live, failing),
        None
    );
    assert_eq!(
        calls.get(),
        1,
        "failure inside the back-off must not re-run"
    );
    let later = start + HOST_DISPLAY_RETRY_AFTER;
    assert_eq!(
        resolve_cached(&cache, later, assume_live, || Some(display(":0", None))),
        Some(display(":0", None))
    );
}
