//! YAN-2832: the scoped sweep of a prefix-deps check ends exactly the
//! check's processes, on the host (the real `sweep.sh`, run locally) and
//! locally, and never another process on the same prefix.

use std::collections::HashSet;
use std::fs;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use crosshook_core::prefix_deps::runner::CHECK_SCOPE_ENV;
use nix::sys::signal::{killpg, Signal};
use nix::unistd::Pid;

use super::super::sweep::{protected_pids, sweep_scope_until_clear_with};
use super::sweep_on_host_with;
use super::tests::{alive, reap, spawn_escapee, wait_gone, GRACE, TIMEOUT};
use crate::jobs::PrefixSweep;

const SCOPE: &str = "0f1e2d3c4b5a69788796a5b4c3d2e1f0";

/// Stand-in for `flatpak-spawn --host --watch-bus --clear-env --env=K=V…
/// PROGRAM ARGS…`: starts PROGRAM in its own session with only the `--env`
/// variables, as `flatpak-session-helper` does on the host, then waits for it
/// like the proxy. Killing the shim does not end the host process: the worst
/// case of `--watch-bus`, whose `SIGINT` a hung winetricks may ignore.
const FLATPAK_SPAWN_SHIM: &str = r#"#!/bin/sh
set -u
n=$#
i=0
parsing=1
while [ "$i" -lt "$n" ]; do
  arg=$1
  shift
  i=$((i + 1))
  if [ "$parsing" = 1 ]; then
    case $arg in
      --host | --watch-bus | --clear-env) continue ;;
      --env=*)
        set -- "$@" "${arg#--env=}"
        continue
        ;;
      *) parsing=0 ;;
    esac
  fi
  set -- "$@" "$arg"
done
setsid env -i "$@" </dev/null >/dev/null 2>&1 &
wait
"#;

fn write_script(path: &Path, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    fs::write(path, body).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// A hung `winetricks list-installed` stand-in that ignores `SIGINT`/`SIGTERM`
/// and starts a "wineserver" that leaves its session; both record their pids.
fn hung_tool(dir: &Path) -> String {
    let path = dir.join("winetricks");
    write_script(
        &path,
        &format!(
            "#!/bin/sh\ntrap '' INT TERM HUP\necho $$ > '{tool}'\nsetsid sh -c 'echo $$ > \"$0\"; exec sleep 300' '{wine}' &\nsleep 300\n",
            tool = dir.join("tool.pid").display(),
            wine = dir.join("wine.pid").display(),
        ),
    );
    path.to_string_lossy().into_owned()
}

/// Spawns `command`, retrying while a script just written is still busy
/// (`ETXTBSY`: a parallel test forked while its write fd was open).
fn spawn_retrying(command: &mut Command) -> std::process::Child {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        match command.spawn() {
            Err(error)
                if error.kind() == std::io::ErrorKind::ExecutableFileBusy
                    && Instant::now() < deadline =>
            {
                thread::sleep(Duration::from_millis(10));
            }
            result => return result.unwrap(),
        }
    }
}

fn wait_pid(path: &Path) -> u32 {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        if let Some(pid) = fs::read_to_string(path)
            .ok()
            .and_then(|text| text.trim().parse().ok())
        {
            return pid;
        }
        assert!(Instant::now() < deadline, "no pid in {}", path.display());
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn killing_the_flatpak_spawn_proxy_leaves_the_host_check_until_its_scope_is_swept() {
    let dir = tempfile::tempdir().unwrap();
    let prefix = fs::canonicalize(dir.path()).unwrap().join("pfx");
    fs::create_dir_all(&prefix).unwrap();
    let game = spawn_escapee(dir.path(), "game", &[("WINEPREFIX", &prefix)]);
    let shim = dir.path().join("flatpak-spawn");
    write_script(&shim, FLATPAK_SPAWN_SHIM);
    let tool = hung_tool(dir.path());

    let mut proxy = Command::new(&shim);
    proxy
        .args(["--host", "--watch-bus", "--clear-env"])
        .arg(format!(
            "--env=PATH={}",
            std::env::var("PATH").unwrap_or_default()
        ))
        .arg(format!("--env=WINEPREFIX={}", prefix.display()))
        .arg(format!("--env={CHECK_SCOPE_ENV}={SCOPE}"))
        .arg(&tool)
        .arg("list-installed")
        .process_group(0);
    let mut proxy = spawn_retrying(&mut proxy);
    let host_tool = wait_pid(&dir.path().join("tool.pid"));
    let host_wine = wait_pid(&dir.path().join("wine.pid"));

    // What the check's timeout does: kill the sandbox-side process group.
    let proxy_group = Pid::from_raw(i32::try_from(proxy.id()).unwrap());
    killpg(proxy_group, Signal::SIGKILL).unwrap();
    proxy.wait().unwrap();
    let survived = alive(host_tool) && alive(host_wine);

    let sweep = sweep_scope_until_clear_with(&prefix, SCOPE, true, &HashSet::new(), GRACE);

    let tool_gone = wait_gone(host_tool);
    let wine_gone = wait_gone(host_wine);
    let game_alive = alive(game);
    for pid in [host_tool, host_wine, game] {
        reap(pid);
    }
    assert!(survived, "the host stand-ins must outlive the proxy kill");
    assert_eq!(sweep, PrefixSweep::Clear);
    assert!(tool_gone, "the host winetricks survived the scoped sweep");
    assert!(wine_gone, "the host Wine process survived the scoped sweep");
    assert!(
        game_alive,
        "the scoped sweep killed another process on the prefix"
    );
}

#[test]
fn local_scoped_sweep_ends_only_the_checks_processes() {
    let dir = tempfile::tempdir().unwrap();
    let prefix = fs::canonicalize(dir.path()).unwrap().join("pfx");
    fs::create_dir_all(&prefix).unwrap();
    let game = spawn_escapee(dir.path(), "game", &[("WINEPREFIX", &prefix)]);
    let other_scope = dir.path().join("other");
    let other = spawn_escapee(
        dir.path(),
        "other",
        &[("WINEPREFIX", &prefix), (CHECK_SCOPE_ENV, &other_scope)],
    );
    let ours = spawn_escapee(
        dir.path(),
        "ours",
        &[("WINEPREFIX", &prefix), (CHECK_SCOPE_ENV, Path::new(SCOPE))],
    );

    let sweep = sweep_scope_until_clear_with(&prefix, SCOPE, false, &protected_pids(), GRACE);

    let ours_gone = wait_gone(ours);
    let (game_alive, other_alive) = (alive(game), alive(other));
    for pid in [game, other, ours] {
        reap(pid);
    }
    assert_eq!(sweep, PrefixSweep::Clear);
    assert!(ours_gone, "the check's process survived the scoped sweep");
    assert!(game_alive, "the scoped sweep killed an unscoped process");
    assert!(
        other_alive,
        "the scoped sweep killed another check's process"
    );
}

#[test]
fn host_scoped_sweep_needs_the_scope_and_the_prefix() {
    let dir = tempfile::tempdir().unwrap();
    let prefix = fs::canonicalize(dir.path()).unwrap().join("pfx");
    let elsewhere = fs::canonicalize(dir.path()).unwrap().join("elsewhere");
    fs::create_dir_all(&prefix).unwrap();
    fs::create_dir_all(&elsewhere).unwrap();
    let foreign = spawn_escapee(
        dir.path(),
        "foreign",
        &[
            ("WINEPREFIX", &elsewhere),
            (CHECK_SCOPE_ENV, Path::new(SCOPE)),
        ],
    );

    let sweep = sweep_on_host_with(&prefix, Some(SCOPE), GRACE, Command::new("sh"), TIMEOUT);

    let foreign_alive = alive(foreign);
    reap(foreign);
    assert_eq!(sweep, PrefixSweep::Clear);
    assert!(foreign_alive, "a scoped sweep reached another prefix");
}

#[test]
fn host_sweep_refuses_a_malformed_scope() {
    let dir = tempfile::tempdir().unwrap();
    let prefix = fs::canonicalize(dir.path()).unwrap().join("pfx");
    fs::create_dir_all(&prefix).unwrap();
    let escapee = spawn_escapee(dir.path(), "escapee", &[("WINEPREFIX", &prefix)]);

    let results: Vec<PrefixSweep> = ["a b", "x*", "", "$(id)"]
        .into_iter()
        .map(|scope| sweep_on_host_with(&prefix, Some(scope), GRACE, Command::new("sh"), TIMEOUT))
        .collect();

    let escapee_alive = alive(escapee);
    reap(escapee);
    assert!(
        results
            .iter()
            .all(|sweep| *sweep == PrefixSweep::Incomplete { survivors: 0 }),
        "{results:?}"
    );
    assert!(
        escapee_alive,
        "a malformed scope must not fall back to a prefix sweep"
    );
}

/// Like `spawn_escapee`, but the process runs as `comm`, the way wineserver
/// and the Wine services show up: a script of that name that blocks in a
/// shell builtin (opening a FIFO nobody writes), so no child of another name
/// appears. (A symlink to `sleep` does not work with multi-call coreutils.)
fn spawn_named_escapee(dir: &Path, comm: &str, env: &[(&str, &Path)]) -> u32 {
    let bin = dir.join("bin");
    let fifo = dir.join("never-written.fifo");
    if !fifo.exists() {
        fs::create_dir_all(&bin).unwrap();
        nix::unistd::mkfifo(&fifo, nix::sys::stat::Mode::S_IRWXU).unwrap();
    }
    let program = bin.join(comm);
    let pid_file = dir.join(format!("{comm}.pid"));
    write_script(
        &program,
        &format!(
            "#!/bin/sh\necho $$ > '{}'\nread -r _ < '{}'\n",
            pid_file.display(),
            fifo.display()
        ),
    );
    let assignments = env
        .iter()
        .map(|(key, value)| format!("{key}={}", value.display()))
        .collect::<Vec<_>>();
    let mut launcher = Command::new("sh");
    launcher
        .arg("-c")
        .arg("program=$1; shift; env \"$@\" setsid \"$program\" &")
        .arg("sh")
        .arg(&program)
        .args(&assignments);
    assert!(spawn_retrying(&mut launcher).wait().unwrap().success());
    wait_pid(&pid_file)
}

/// Waits until `pid` runs as `comm` (after its `exec`).
fn wait_comm(pid: u32, comm: &str) {
    let deadline = Instant::now() + TIMEOUT;
    while !fs::read_to_string(format!("/proc/{pid}/comm")).is_ok_and(|text| text.trim() == comm) {
        assert!(Instant::now() < deadline, "{pid} never ran as {comm}");
        thread::sleep(Duration::from_millis(10));
    }
}

/// The check's "wineserver" and "services.exe" plus one of its clients, all
/// scoped, on `prefix`.
fn scoped_wine_tree(dir: &Path, prefix: &Path) -> (u32, u32, u32) {
    let scoped: &[(&str, &Path)] = &[("WINEPREFIX", prefix), (CHECK_SCOPE_ENV, Path::new(SCOPE))];
    let server = spawn_named_escapee(dir, "wineserver", scoped);
    let services = spawn_named_escapee(dir, "services.exe", scoped);
    let client = spawn_named_escapee(dir, "wineboot.exe", scoped);
    wait_comm(server, "wineserver");
    wait_comm(services, "services.exe");
    wait_comm(client, "wineboot.exe");
    (server, services, client)
}

/// Runs `sweep` (local or host) on a check tree that shares its prefix with
/// an unscoped "game", then on one that does not.
fn assert_shared_wine_processes_are_spared(sweep: impl Fn(&Path) -> PrefixSweep) {
    let dir = tempfile::tempdir().unwrap();
    let prefix = fs::canonicalize(dir.path()).unwrap().join("pfx");
    fs::create_dir_all(&prefix).unwrap();
    let (server, services, client) = scoped_wine_tree(dir.path(), &prefix);
    let game = spawn_escapee(dir.path(), "game", &[("WINEPREFIX", &prefix)]);

    let shared = sweep(&prefix);
    let client_gone = wait_gone(client);
    let spared = alive(server) && alive(services) && alive(game);
    reap(game);
    let game_gone = wait_gone(game);
    // Alone on the prefix again: the shared processes go too.
    let alone = sweep(&prefix);
    let (server_gone, services_gone) = (wait_gone(server), wait_gone(services));
    for pid in [server, services, client, game] {
        if alive(pid) {
            reap(pid);
        }
    }
    assert_eq!(shared, PrefixSweep::Clear);
    assert!(client_gone, "the check's Wine client survived");
    assert!(spared, "a shared Wine process or the game was killed");
    assert!(game_gone);
    assert_eq!(alone, PrefixSweep::Clear);
    assert!(
        server_gone && services_gone,
        "an unshared Wine process survived"
    );
}

#[test]
fn local_scoped_sweep_spares_shared_wine_processes_while_the_prefix_is_shared() {
    assert_shared_wine_processes_are_spared(|prefix| {
        sweep_scope_until_clear_with(prefix, SCOPE, false, &protected_pids(), GRACE)
    });
}

#[test]
fn host_scoped_sweep_spares_shared_wine_processes_while_the_prefix_is_shared() {
    assert_shared_wine_processes_are_spared(|prefix| {
        sweep_scope_until_clear_with(prefix, SCOPE, true, &HashSet::new(), GRACE)
    });
}

#[test]
fn host_script_lists_the_same_shared_wine_processes() {
    let script = super::HOST_SWEEP_SCRIPT;
    let line = script
        .lines()
        .find_map(|line| line.strip_prefix("SHARED_WINE='"))
        .and_then(|rest| rest.strip_suffix('\''))
        .expect("SHARED_WINE line");
    let listed: Vec<&str> = line.split(' ').collect();
    assert_eq!(listed, super::super::sweep::SHARED_WINE_PROCESSES);
}
