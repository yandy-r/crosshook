//! Background CPU priority for job children that must not compete with the UI.
//!
//! An installer runs a whole Wine prefix: wineserver, services, device
//! drivers and the installer itself. When the installer exits, that prefix
//! winds down at the very moment the UI opens the install review, and on E1
//! the scheduler shared the UI thread's core with those processes, so the
//! review's opening frames waited out their time slices (YAN-3237). A child
//! started at [`BACKGROUND_NICE`] (and every process it starts, which
//! inherits it) yields to the UI whenever they share a core, and runs at full
//! speed otherwise.
//!
//! The priority applies to the process CrossHook spawns. Under Flatpak that
//! is the `flatpak-spawn --host` proxy; the host-side child does not inherit
//! it.

use tokio::process::Command;

/// The niceness of a background child: low enough that the UI wins a shared
/// core, high enough that an otherwise idle system runs it at full speed.
pub(crate) const BACKGROUND_NICE: i32 = 10;

/// Starts `command` at [`BACKGROUND_NICE`]. Raising one's own niceness needs
/// no privilege; should it still fail, the child runs at the normal priority
/// rather than not at all.
pub(crate) fn run_in_background(command: &mut Command) {
    // SAFETY: the hook runs in the forked child before `exec`; it only makes
    // the async-signal-safe `setpriority` syscall, touching no lock or
    // allocation inherited from the parent.
    unsafe {
        command.pre_exec(|| {
            let _ = nix::libc::setpriority(nix::libc::PRIO_PROCESS as _, 0, BACKGROUND_NICE);
            Ok(())
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The niceness (`/proc/<pid>/stat` field 19) a `sh` child reports.
    async fn child_niceness(background: bool) -> i32 {
        let mut command = Command::new("sh");
        command
            .arg("-c")
            .arg("cut -d ' ' -f 19 /proc/$$/stat")
            .stdout(std::process::Stdio::piped());
        if background {
            run_in_background(&mut command);
        }
        let output = command.output().await.expect("sh runs");
        String::from_utf8(output.stdout)
            .expect("utf-8")
            .trim()
            .parse()
            .expect("a niceness")
    }

    #[tokio::test]
    async fn a_background_child_runs_at_the_background_niceness() {
        let own = child_niceness(false).await;
        let background = child_niceness(true).await;
        // An unprivileged process can only raise its niceness, so a shell
        // already above it keeps its own.
        assert_eq!(background, own.max(BACKGROUND_NICE));
    }
}
