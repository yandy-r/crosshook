//! Stale-display handling: the host lookup only returns a live X server, and a
//! cached display is re-validated (in the sandbox, without a host call) before
//! it is reused. Uses real Unix sockets in a temp directory and the real
//! `/proc/net/unix`.

use std::cell::Cell;
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixListener};
use std::path::Path;
use std::process::{Command as StdCommand, Stdio};
use std::time::{Duration, Instant};

use nix::fcntl::AT_FDCWD;
use nix::sys::stat::{utimensat, UtimensatFlags};
use nix::sys::time::TimeSpec;

use super::super::host_display::{
    display_liveness, host_display_lookup_command, listening_x11_displays, lookup_host_display,
    read_proc_net_unix, resolve_cached, HostDisplayCache, HostX11Display, X11Liveness,
    HOST_DISPLAY_PROBE_INTERVAL, HOST_DISPLAY_RETRY_AFTER, PROC_NET_UNIX,
};

/// A temp directory under `/tmp`, so socket paths fit `sun_path` (108 bytes)
/// whatever `TMPDIR` is.
fn tempdir() -> tempfile::TempDir {
    tempfile::tempdir_in("/tmp").unwrap()
}

fn display(value: &str) -> HostX11Display {
    HostX11Display {
        display: value.to_string(),
        xauthority: None,
    }
}

fn dir_str(dir: &tempfile::TempDir) -> &str {
    dir.path().to_str().unwrap()
}

/// A socket file left behind by an X server that is gone: bound, then closed.
fn dead_socket(path: &Path) {
    drop(UnixListener::bind(path).unwrap());
    assert!(path.exists(), "the stale socket file must remain");
    wait_until_unlisted(path);
}

/// Waits (bounded) until a closed listener leaves `/proc/net/unix`, in case a
/// concurrently forked test child briefly held its descriptor.
fn wait_until_unlisted(path: &Path) {
    let path = path.to_str().unwrap();
    for _ in 0..200 {
        if !proc_text().lines().any(|line| line.ends_with(path)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("closed listener {path} still listed");
}

/// Sets `path`'s mtime (sockets cannot be opened, so no `File::set_modified`).
fn set_mtime(path: &Path, secs: i64) {
    let time = TimeSpec::new(secs, 0);
    utimensat(
        AT_FDCWD,
        path,
        &time,
        &time,
        UtimensatFlags::NoFollowSymlink,
    )
    .unwrap();
}

fn proc_text() -> String {
    read_proc_net_unix(PROC_NET_UNIX).expect("/proc/net/unix is readable in tests")
}

/// The lookup script run locally with a controlled session environment.
fn script(socket_dir: &str, proc_path: &str, envs: &[(&str, &str)]) -> Option<HostX11Display> {
    let mut cmd: StdCommand = host_display_lookup_command(false, socket_dir, proc_path);
    cmd.env_remove("DISPLAY")
        .env_remove("XAUTHORITY")
        .stdin(Stdio::null());
    for (key, value) in envs {
        cmd.env(key, value);
    }
    lookup_host_display(cmd)
}

// --- in-sandbox liveness (/proc/net/unix) ---------------------------------

#[test]
fn listening_displays_lists_live_path_listeners_only() {
    let dir = tempdir();
    let _live = UnixListener::bind(dir.path().join("X3")).unwrap();
    dead_socket(&dir.path().join("X4"));
    // Any user can bind an abstract name, so it proves nothing.
    let abstract_name = format!("{}/X6", dir_str(&dir));
    let _abstract =
        UnixListener::bind_addr(&SocketAddr::from_abstract_name(abstract_name.as_bytes()).unwrap())
            .unwrap();
    let _not_x = UnixListener::bind(dir.path().join("Xfoo")).unwrap();

    let live = listening_x11_displays(&proc_text(), dir_str(&dir));
    assert_eq!(live.into_iter().collect::<Vec<_>>(), vec![3]);
}

#[test]
fn listening_displays_ignores_other_directories_and_non_listeners() {
    let text = "Num       RefCount Protocol Flags    Type St Inode Path\n\
                0000: 00000002 00000000 00010000 0001 01 1 /other/X0\n\
                0000: 00000003 00000000 00000000 0001 03 2 /sock/X1\n\
                0000: 00000002 00000000 00010000 0001 01 3 /sock/X2\n\
                0000: 00000002 00000000 00010000 0001 01 4 /sock/X2x\n\
                0000: 00000002 00000000 00010000 0001 01 5\n";
    let live = listening_x11_displays(text, "/sock");
    assert_eq!(live.into_iter().collect::<Vec<_>>(), vec![2]);
}

#[test]
fn liveness_live_for_listening_socket() {
    let dir = tempdir();
    let _live = UnixListener::bind(dir.path().join("X3")).unwrap();
    let text = proc_text();
    assert_eq!(
        display_liveness(":3", Some(&text), dir_str(&dir)),
        X11Liveness::Live
    );
    assert_eq!(
        display_liveness(":3.0", Some(&text), dir_str(&dir)),
        X11Liveness::Live
    );
}

#[test]
fn liveness_dead_for_stale_socket_when_another_server_listens() {
    let dir = tempdir();
    dead_socket(&dir.path().join("X0"));
    let _restarted = UnixListener::bind(dir.path().join("X1")).unwrap();
    assert_eq!(
        display_liveness(":0", Some(&proc_text()), dir_str(&dir)),
        X11Liveness::Dead
    );
}

#[test]
fn liveness_unknown_when_nothing_can_be_proven() {
    let dir = tempdir();
    dead_socket(&dir.path().join("X0"));
    let text = proc_text();
    // No X listener visible at all (own network namespace, or X is down).
    assert_eq!(
        display_liveness(":0", Some(&text), dir_str(&dir)),
        X11Liveness::Unknown
    );
    // `/proc/net/unix` unreadable.
    assert_eq!(
        display_liveness(":0", None, dir_str(&dir)),
        X11Liveness::Unknown
    );
    // TCP displays cannot be checked through Unix sockets.
    let _live = UnixListener::bind(dir.path().join("X1")).unwrap();
    let text = proc_text();
    for remote in ["localhost:0", "host.lan:10.0"] {
        assert_eq!(
            display_liveness(remote, Some(&text), dir_str(&dir)),
            X11Liveness::Unknown
        );
    }
}

#[test]
fn read_proc_net_unix_returns_none_when_unreadable() {
    let dir = tempdir();
    assert_eq!(
        read_proc_net_unix(dir.path().join("missing").to_str().unwrap()),
        None
    );
}

// --- cache re-validation ----------------------------------------------------

#[test]
fn cache_probes_live_display_at_most_once_per_interval_without_lookup() {
    let cache = HostDisplayCache::new();
    let start = Instant::now();
    let probes = Cell::new(0);
    let live = |_: &HostX11Display| {
        probes.set(probes.get() + 1);
        X11Liveness::Live
    };
    let no_lookup = || panic!("a live cached display must not be looked up");
    assert_eq!(
        resolve_cached(&cache, start, live, || Some(display(":0"))),
        Some(display(":0"))
    );
    assert_eq!(
        resolve_cached(&cache, start, live, no_lookup),
        Some(display(":0"))
    );
    assert_eq!(probes.get(), 0, "a fresh lookup is not re-probed at once");
    let later = start + HOST_DISPLAY_PROBE_INTERVAL;
    assert_eq!(
        resolve_cached(&cache, later, live, no_lookup),
        Some(display(":0"))
    );
    assert_eq!(
        resolve_cached(&cache, later, live, no_lookup),
        Some(display(":0"))
    );
    assert_eq!(probes.get(), 1, "one probe per interval");
}

#[test]
fn cache_keeps_display_whose_liveness_is_unknown() {
    let cache = HostDisplayCache::new();
    let start = Instant::now();
    let unknown = |_: &HostX11Display| X11Liveness::Unknown;
    resolve_cached(&cache, start, unknown, || Some(display(":0")));
    assert_eq!(
        resolve_cached(
            &cache,
            start + HOST_DISPLAY_PROBE_INTERVAL,
            unknown,
            || panic!("unknown must not look up")
        ),
        Some(display(":0"))
    );
}

#[test]
fn cache_follows_display_number_change_after_xwayland_restart() {
    let dir = tempdir();
    let socket_dir = dir_str(&dir).to_string();
    let probe = |cached: &HostX11Display| {
        display_liveness(&cached.display, Some(&proc_text()), &socket_dir)
    };
    let cache = HostDisplayCache::new();
    let start = Instant::now();

    let first = UnixListener::bind(dir.path().join("X0")).unwrap();
    assert_eq!(
        resolve_cached(&cache, start, probe, || Some(display(":0"))),
        Some(display(":0"))
    );

    // Xwayland crashes (its socket file stays) and restarts on :1.
    drop(first);
    wait_until_unlisted(&dir.path().join("X0"));
    let _restarted = UnixListener::bind(dir.path().join("X1")).unwrap();
    let later = start + HOST_DISPLAY_PROBE_INTERVAL;
    let lookups = Cell::new(0);
    let relookup = || {
        lookups.set(lookups.get() + 1);
        Some(display(":1"))
    };
    assert_eq!(
        resolve_cached(&cache, later, probe, relookup),
        Some(display(":1"))
    );
    assert_eq!(lookups.get(), 1);
    assert_eq!(
        resolve_cached(
            &cache,
            later + HOST_DISPLAY_PROBE_INTERVAL,
            probe,
            || panic!("the new display is live and cached")
        ),
        Some(display(":1"))
    );
}

#[test]
fn dead_cached_display_is_dropped_even_inside_failure_backoff() {
    let cache = HostDisplayCache::new();
    let start = Instant::now();
    resolve_cached(&cache, start, |_| X11Liveness::Live, || Some(display(":0")));
    let dead = |_: &HostX11Display| X11Liveness::Dead;
    let later = start + HOST_DISPLAY_PROBE_INTERVAL;
    // The server is gone and no new one is found: omit DISPLAY, back off.
    assert_eq!(resolve_cached(&cache, later, dead, || None), None);
    assert_eq!(
        resolve_cached(
            &cache,
            later + HOST_DISPLAY_PROBE_INTERVAL,
            dead,
            || panic!("failure backs off")
        ),
        None
    );
}

#[test]
fn host_and_sandbox_disagreement_does_not_repeat_lookups() {
    let cache = HostDisplayCache::new();
    let start = Instant::now();
    resolve_cached(&cache, start, |_| X11Liveness::Live, || Some(display(":0")));
    let dead = |_: &HostX11Display| X11Liveness::Dead;
    let later = start + HOST_DISPLAY_PROBE_INTERVAL;
    // The host still reports :0 although the sandbox sees it dead.
    assert_eq!(
        resolve_cached(&cache, later, dead, || Some(display(":0"))),
        Some(display(":0"))
    );
    let no_probe = |_: &HostX11Display| -> X11Liveness { panic!("probe is suspended") };
    assert_eq!(
        resolve_cached(
            &cache,
            later + HOST_DISPLAY_PROBE_INTERVAL,
            no_probe,
            || panic!("no repeated lookup")
        ),
        Some(display(":0"))
    );
    let lookups = Cell::new(0);
    let relookup = || {
        lookups.set(lookups.get() + 1);
        Some(display(":1"))
    };
    assert_eq!(
        resolve_cached(&cache, later + HOST_DISPLAY_RETRY_AFTER, dead, relookup),
        Some(display(":1"))
    );
    assert_eq!(lookups.get(), 1, "probing resumes after the back-off");
}

// --- host script: live sockets only, newest first ---------------------------

#[test]
fn script_skips_dead_socket_in_fallback() {
    let dir = tempdir();
    dead_socket(&dir.path().join("X0"));
    assert_eq!(script(dir_str(&dir), PROC_NET_UNIX, &[]), None);
}

#[test]
fn script_rejects_abstract_only_listener() {
    let dir = tempdir();
    dead_socket(&dir.path().join("X6"));
    let abstract_name = format!("{}/X6", dir_str(&dir));
    let _squatter =
        UnixListener::bind_addr(&SocketAddr::from_abstract_name(abstract_name.as_bytes()).unwrap())
            .unwrap();
    assert_eq!(script(dir_str(&dir), PROC_NET_UNIX, &[]), None);
    assert_eq!(
        script(dir_str(&dir), PROC_NET_UNIX, &[("DISPLAY", ":6")]),
        None
    );
}

#[test]
fn script_rejects_session_display_when_no_server_listens() {
    let dir = tempdir();
    dead_socket(&dir.path().join("X0"));
    assert_eq!(
        script(dir_str(&dir), PROC_NET_UNIX, &[("DISPLAY", ":0")]),
        None
    );
}

#[test]
fn script_prefers_newest_live_socket() {
    let dir = tempdir();
    let _older = UnixListener::bind(dir.path().join("X7")).unwrap();
    let _newer = UnixListener::bind(dir.path().join("X2")).unwrap();
    dead_socket(&dir.path().join("X9"));
    set_mtime(&dir.path().join("X7"), 1_000_000);
    set_mtime(&dir.path().join("X2"), 2_000_000);
    set_mtime(&dir.path().join("X9"), 3_000_000);
    assert_eq!(
        script(dir_str(&dir), PROC_NET_UNIX, &[]),
        Some(display(":2"))
    );

    set_mtime(&dir.path().join("X7"), 2_500_000);
    assert_eq!(
        script(dir_str(&dir), PROC_NET_UNIX, &[]),
        Some(display(":7"))
    );
}

#[test]
fn script_replaces_dead_session_display_with_live_socket() {
    let dir = tempdir();
    dead_socket(&dir.path().join("X0"));
    let _restarted = UnixListener::bind(dir.path().join("X1")).unwrap();
    assert_eq!(
        script(
            dir_str(&dir),
            PROC_NET_UNIX,
            &[("DISPLAY", ":0"), ("XAUTHORITY", "/run/user/1000/old-auth")]
        ),
        Some(display(":1"))
    );
}

#[test]
fn script_keeps_live_session_display() {
    let dir = tempdir();
    let _live = UnixListener::bind(dir.path().join("X0")).unwrap();
    let _other = UnixListener::bind(dir.path().join("X1")).unwrap();
    assert_eq!(
        script(
            dir_str(&dir),
            PROC_NET_UNIX,
            &[("DISPLAY", ":0.0"), ("XAUTHORITY", "/run/user/1000/auth")]
        ),
        Some(HostX11Display {
            display: ":0.0".to_string(),
            xauthority: Some("/run/user/1000/auth".to_string()),
        })
    );
}

#[test]
fn script_trusts_session_display_it_cannot_check() {
    let dir = tempdir();
    let missing_proc = dir.path().join("no-proc-net-unix");
    let missing_proc = missing_proc.to_str().unwrap();
    // No `/proc/net/unix`: the session value is kept, the fallback refuses.
    assert_eq!(
        script(dir_str(&dir), missing_proc, &[("DISPLAY", ":0")]),
        Some(display(":0"))
    );
    let _live = UnixListener::bind(dir.path().join("X1")).unwrap();
    assert_eq!(script(dir_str(&dir), missing_proc, &[]), None);
    // A TCP display is not checked through Unix sockets.
    assert_eq!(
        script(
            dir_str(&dir),
            PROC_NET_UNIX,
            &[("DISPLAY", "localhost:10.0")]
        ),
        Some(display("localhost:10.0"))
    );
}
