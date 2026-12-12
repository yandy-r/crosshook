//! Crate-wide test fixtures.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// `PATH` for the writer child, independent of the test process's own.
const WRITER_PATH: &str = "/usr/bin:/bin";

/// Writes `contents` to `path` as an executable (`0755`) file.
///
/// A child `/bin/sh` creates the file, so this test process never holds a
/// writable descriptor to it. If it did, a sibling test's `fork` could inherit
/// that descriptor until its `exec`, and running the file in that window
/// fails with `ETXTBSY` (YAN-2811, YAN-3283).
pub(crate) fn write_executable(path: &Path, contents: impl AsRef<[u8]>) {
    let mut writer = Command::new("/bin/sh")
        .args(["-c", "cat > \"$1\" && chmod 755 \"$1\"", "sh"])
        .arg(path)
        .env_clear()
        .env("PATH", WRITER_PATH)
        .stdin(Stdio::piped())
        .spawn()
        .expect("spawn the executable writer");
    writer
        .stdin
        .take()
        .expect("writer stdin")
        .write_all(contents.as_ref())
        .expect("write the executable");
    let status = writer.wait().expect("wait for the executable writer");
    assert!(status.success(), "executable writer failed: {status}");
}

/// Writes a fake tool `name` in `dir` running `script`, and returns its path.
pub(crate) fn make_fake_binary(dir: &Path, name: &str, script: &str) -> String {
    let path = dir.join(name);
    write_executable(&path, script);
    path.to_string_lossy().into_owned()
}

mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn make_fake_binary_writes_a_0755_script() {
        let tmp = tempfile::tempdir().unwrap();
        let script = "#!/bin/sh\nexit 0\n";
        let path = make_fake_binary(tmp.path(), "tool", script);

        assert_eq!(path, tmp.path().join("tool").to_string_lossy());
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o755);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), script);
    }

    #[test]
    fn write_executable_replaces_an_existing_file() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("tool");
        write_executable(&path, b"first contents that are longer");
        write_executable(&path, b"second");

        assert_eq!(std::fs::read(&path).unwrap(), b"second");
    }
}
