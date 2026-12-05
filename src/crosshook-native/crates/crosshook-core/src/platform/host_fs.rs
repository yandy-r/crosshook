use std::ffi::OsString;
use std::io::{self, Read};
use std::path::Path;
use std::process::{Child, Command as StdCommand, Stdio};
use std::time::{Duration, Instant};

use super::detect::{is_flatpak, normalize_flatpak_host_path};
use super::gateway::{host_std_command, host_std_command_lifecycle_with};

pub(crate) fn is_executable_file_sync(path: &Path) -> bool {
    let metadata = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(_) => return false,
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        metadata.is_file()
    }
}

/// Returns true if `path` may be probed on the host for system Steam compat-tool directories.
/// Only absolute paths under `/usr` (no `..`) are allowed.
pub(crate) fn is_allowed_host_system_compat_listing_path(path: &Path) -> bool {
    if !path.is_absolute() {
        return false;
    }
    if path
        .components()
        .any(|component| matches!(component, std::path::Component::ParentDir))
    {
        return false;
    }
    let root = Path::new("/usr");
    path.starts_with(root)
}

/// Returns whether `path` exists as a directory on the host when in Flatpak.
pub fn host_path_is_dir(path: &Path) -> bool {
    if !is_allowed_host_system_compat_listing_path(path) {
        return false;
    }
    if !is_flatpak() {
        return path.is_dir();
    }
    let mut cmd = host_std_command("test");
    cmd.arg("-d").arg(path);
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::null());
    cmd.stderr(Stdio::null());
    cmd.status().map(|s| s.success()).unwrap_or(false)
}

/// Reads directory entry names from a fixed system location on the host (Flatpak) or locally.
pub fn host_read_dir_names(path: &Path) -> io::Result<Vec<OsString>> {
    if !is_allowed_host_system_compat_listing_path(path) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "path is not an allowed host system compat listing root",
        ));
    }
    if !is_flatpak() {
        let mut out = Vec::new();
        for entry in std::fs::read_dir(path)? {
            let entry = entry?;
            out.push(entry.file_name());
        }
        out.sort();
        return Ok(out);
    }
    let mut cmd = host_std_command("ls");
    cmd.arg("-1").arg("--").arg(path);
    cmd.stdin(Stdio::null());
    let output = cmd.output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "host ls failed with status {}",
            output.status.code().unwrap_or(-1)
        )));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut names: Vec<OsString> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(OsString::from)
        .collect();
    names.sort();
    Ok(names)
}

/// Reads a file from the host filesystem when in Flatpak (via `cat`); `path` must pass
/// [`is_allowed_host_system_compat_listing_path`] and include a final component (tool directory).
pub fn host_read_file_bytes_if_system_path(path: &Path) -> io::Result<Vec<u8>> {
    if !is_allowed_host_system_compat_listing_path(path) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "path is not under an allowed host system prefix",
        ));
    }
    if !is_flatpak() {
        return std::fs::read(path);
    }
    let mut cmd = host_std_command("cat");
    cmd.arg(path);
    cmd.stdin(Stdio::null());
    let output = cmd.output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "host cat failed: {}",
            output.status
        )));
    }
    Ok(output.stdout)
}

/// How long one bounded host file read may take before its child is killed,
/// matching the game-image HTTP client's request timeout.
const HOST_FILE_READ_TIMEOUT: Duration = Duration::from_secs(15);
/// How often the bounded host read polls its child while it runs.
const HOST_FILE_READ_POLL: Duration = Duration::from_millis(25);
/// Block size of the bounded host read (`dd bs=`); its block count covers the cap.
pub(crate) const HOST_READ_BLOCK_BYTES: u64 = 64 * 1024;
/// Fixed, path-free error texts: `dd`'s stderr quotes the path and is discarded.
const HOST_READ_FAILED: &str = "host file read failed";
const HOST_READ_TIMED_OUT: &str = "host file read timed out";

/// Reads at most `max_bytes + 1` bytes of the host file `path` through the
/// platform gateway.
///
/// For a file the Flatpak sandbox cannot see: a portal pick is resolved to its
/// real host path, which may lie outside the static mounts, so `std::fs` in the
/// sandbox cannot read it (the typed-path check probes such paths on the host
/// the same way, with `test`). The host `dd` is bounded up front (`bs=`/`count=`
/// cover the cap), only the first `cap` bytes of stdout are kept and the rest
/// drained so the child never blocks on a full pipe, and a read that does not
/// finish within [`HOST_FILE_READ_TIMEOUT`] is killed. The extra byte lets the
/// caller tell an exact-limit file from an oversized one. Under Flatpak the
/// command is `flatpak-spawn --host --watch-bus dd …` through
/// [`host_std_command_lifecycle_with`], so killing the proxy on timeout also
/// ends the host `dd`; outside it the same `dd` runs locally.
pub(crate) fn host_read_file_bytes_bounded(path: &Path, max_bytes: u64) -> io::Result<Vec<u8>> {
    host_read_file_bytes_bounded_with(path, max_bytes, is_flatpak())
}

/// [`host_read_file_bytes_bounded`] with the Flatpak decision made by the
/// caller, so tests run the same bounded read without a real sandbox. `path`
/// must be absolute; a relative path is refused before anything is run.
pub(crate) fn host_read_file_bytes_bounded_with(
    path: &Path,
    max_bytes: u64,
    flatpak: bool,
) -> io::Result<Vec<u8>> {
    let cap = max_bytes.saturating_add(1);
    let cap = usize::try_from(cap)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, HOST_READ_FAILED))?;
    let cmd = bounded_host_read_command(path, max_bytes, flatpak)?;
    drain_bounded(cmd, cap)
}

/// The bounded host read of `path`: `dd if=<path> bs=… count=…` with the block
/// count that covers `max_bytes + 1` bytes, stdout piped, stderr discarded.
/// Built with the lifecycle gateway so a timeout kill reaches the host `dd`.
pub(crate) fn bounded_host_read_command(
    path: &Path,
    max_bytes: u64,
    flatpak: bool,
) -> io::Result<StdCommand> {
    if !path.is_absolute() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            HOST_READ_FAILED,
        ));
    }
    let blocks = max_bytes.saturating_add(1).div_ceil(HOST_READ_BLOCK_BYTES);
    let mut source = OsString::from("if=");
    source.push(path.as_os_str());
    let mut cmd = host_std_command_lifecycle_with("dd", flatpak);
    cmd.arg(source)
        .arg(format!("bs={HOST_READ_BLOCK_BYTES}"))
        .arg(format!("count={blocks}"))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    Ok(cmd)
}

fn drain_bounded(cmd: StdCommand, cap: usize) -> io::Result<Vec<u8>> {
    drain_bounded_with(cmd, cap, HOST_FILE_READ_TIMEOUT)
}

/// Runs `cmd` and returns its first `cap` stdout bytes.
///
/// stdout is drained on its own thread and only its first `cap` bytes are
/// kept, so a child that writes past the cap finishes instead of blocking on a
/// full pipe. The child is polled until it exits; one still running after
/// `timeout` is killed and the read fails with [`io::ErrorKind::TimedOut`]. A
/// non-zero exit, a spawn failure and a failed drain all map to fixed,
/// path-free errors.
pub(crate) fn drain_bounded_with(
    mut cmd: StdCommand,
    cap: usize,
    timeout: Duration,
) -> io::Result<Vec<u8>> {
    let mut child = cmd
        .spawn()
        .map_err(|error| io::Error::new(error.kind(), HOST_READ_FAILED))?;
    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.wait();
        return Err(io::Error::other(HOST_READ_FAILED));
    };
    let drain = std::thread::spawn(move || keep_first_bytes(&mut stdout, cap));

    let status = match wait_with_deadline(&mut child, timeout) {
        Ok(Some(status)) => status,
        Ok(None) => {
            stop(child, drain);
            return Err(io::Error::new(io::ErrorKind::TimedOut, HOST_READ_TIMED_OUT));
        }
        Err(error) => {
            stop(child, drain);
            return Err(io::Error::new(error.kind(), HOST_READ_FAILED));
        }
    };

    let bytes = drain
        .join()
        .map_err(|_| io::Error::other(HOST_READ_FAILED))??;
    if !status.success() {
        return Err(io::Error::other(HOST_READ_FAILED));
    }
    Ok(bytes)
}

/// Polls `child` until it exits or `timeout` passes; `Ok(None)` means it is
/// still running at the deadline (the caller kills it).
pub(crate) fn wait_with_deadline(
    child: &mut Child,
    timeout: Duration,
) -> io::Result<Option<std::process::ExitStatus>> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status));
        }
        if Instant::now() >= deadline {
            return Ok(None);
        }
        std::thread::sleep(HOST_FILE_READ_POLL);
    }
}

/// Runs `cmd` (stdio already configured by the caller) to completion within
/// `timeout`. A child still running at the deadline is killed and reaped and
/// the run fails with [`io::ErrorKind::TimedOut`]; a non-zero exit fails with
/// [`io::ErrorKind::Other`]. Errors carry no command output; callers map them
/// to their own fixed, path-free texts. Build `cmd` with
/// [`host_std_command_lifecycle_with`] so a kill under Flatpak also ends the
/// host process.
pub(crate) fn run_bounded(mut cmd: StdCommand, timeout: Duration) -> io::Result<()> {
    let mut child = cmd.spawn()?;
    match wait_with_deadline(&mut child, timeout) {
        Ok(Some(status)) if status.success() => Ok(()),
        Ok(Some(status)) => Err(io::Error::other(format!(
            "exited with status {:?}",
            status.code()
        ))),
        Ok(None) => {
            let _ = child.kill();
            let _ = child.wait();
            Err(io::Error::new(io::ErrorKind::TimedOut, "timed out"))
        }
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            Err(error)
        }
    }
}

/// Kills a child that must not keep running and reaps it, which closes its
/// stdout and so ends the drain thread; its result is discarded.
fn stop(mut child: Child, drain: std::thread::JoinHandle<io::Result<Vec<u8>>>) {
    let _ = child.kill();
    let _ = child.wait();
    let _ = drain.join();
}

/// Reads `reader` to EOF, keeping only its first `cap` bytes.
pub(crate) fn keep_first_bytes(reader: &mut impl Read, cap: usize) -> io::Result<Vec<u8>> {
    let mut kept = Vec::new();
    let mut block = vec![0u8; HOST_READ_BLOCK_BYTES as usize];
    loop {
        let read = match reader.read(&mut block) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            other => other?,
        };
        if read == 0 {
            return Ok(kept);
        }
        let room = cap.saturating_sub(kept.len());
        kept.extend_from_slice(&block[..read.min(room)]);
    }
}

/// True if `path` points to a regular file on the host (Flatpak) or locally.
pub fn host_path_is_file(path: &Path) -> bool {
    if !is_allowed_host_system_compat_listing_path(path) {
        return false;
    }
    if !is_flatpak() {
        return path.is_file();
    }
    let mut cmd = host_std_command("test");
    cmd.arg("-f").arg(path);
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::null());
    cmd.stderr(Stdio::null());
    cmd.status().map(|s| s.success()).unwrap_or(false)
}

/// True if `path` points to an executable file on the host (Flatpak) or locally.
pub(crate) fn host_path_is_executable_file(path: &Path) -> bool {
    if !is_allowed_host_system_compat_listing_path(path) {
        return false;
    }
    if !is_flatpak() {
        return is_executable_file_sync(path);
    }
    let mut cmd = host_std_command("test");
    cmd.arg("-f").arg(path).arg("-a").arg("-x").arg(path);
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::null());
    cmd.stderr(Stdio::null());
    cmd.status().map(|s| s.success()).unwrap_or(false)
}

/// Normalizes `path` for Flatpak and checks for a regular file, using host
/// probes only for allowlisted system paths and otherwise relying on the
/// container-visible view (which still includes `/run/host` when present).
pub fn normalized_path_is_file(path: &str) -> bool {
    let normalized = normalize_flatpak_host_path(path);
    let trimmed = normalized.trim();
    if trimmed.is_empty() {
        return false;
    }
    resolved_host_path_is_file(Path::new(trimmed))
}

pub(crate) fn resolved_host_path_is_file(path: &Path) -> bool {
    if is_allowed_host_system_compat_listing_path(path) {
        host_path_is_file(path)
    } else {
        path.is_file()
    }
}

pub fn normalized_path_is_dir(path: &str) -> bool {
    let normalized = normalize_flatpak_host_path(path);
    let trimmed = normalized.trim();
    if trimmed.is_empty() {
        return false;
    }
    let path = Path::new(trimmed);
    if is_allowed_host_system_compat_listing_path(path) {
        host_path_is_dir(path)
    } else {
        path.is_dir()
    }
}

pub fn normalized_path_is_executable_file(path: &str) -> bool {
    let normalized = normalize_flatpak_host_path(path);
    let trimmed = normalized.trim();
    if trimmed.is_empty() {
        return false;
    }
    let path = Path::new(trimmed);
    if is_allowed_host_system_compat_listing_path(path) {
        host_path_is_executable_file(path)
    } else {
        is_executable_file_sync(path)
    }
}

fn normalized_path_host_test(path: &str, flag: &str) -> bool {
    let normalized = normalize_flatpak_host_path(path);
    let trimmed = normalized.trim();
    if trimmed.is_empty() {
        return false;
    }

    let path = Path::new(trimmed);
    if !is_flatpak() {
        return match flag {
            "-e" => path.exists(),
            "-f" => path.is_file(),
            "-d" => path.is_dir(),
            "-x" => is_executable_file_sync(path),
            _ => false,
        };
    }

    if !path.is_absolute() {
        return false;
    }

    let mut cmd = host_std_command("test");
    cmd.arg(flag).arg(path);
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::null());
    cmd.stderr(Stdio::null());
    cmd.status().map(|status| status.success()).unwrap_or(false)
}

/// Returns whether `path` exists on the host-visible filesystem after Flatpak normalization.
pub fn normalized_path_exists_on_host(path: &str) -> bool {
    normalized_path_host_test(path, "-e")
}

/// Normalizes `path` for Flatpak and unconditionally probes the host-visible
/// filesystem for a regular file (via `test -f`), requiring an absolute path
/// when inside Flatpak. Use this when the caller specifically needs a host
/// check even if the system path allowlist would block local probing.
pub fn normalized_path_is_file_on_host(path: &str) -> bool {
    normalized_path_host_test(path, "-f")
}

/// Returns whether `path` is a directory on the host-visible filesystem after Flatpak normalization.
pub fn normalized_path_is_dir_on_host(path: &str) -> bool {
    normalized_path_host_test(path, "-d")
}

/// Returns whether `path` is an executable regular file on the host-visible filesystem after Flatpak normalization.
pub fn normalized_path_is_executable_file_on_host(path: &str) -> bool {
    normalized_path_host_test(path, "-f") && normalized_path_host_test(path, "-x")
}
