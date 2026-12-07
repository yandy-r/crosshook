//! Where the external-game watch learns which Steam apps run.
//!
//! [`RunningAppsSource`] is the seam: production uses [`RegistryVdfSource`]
//! (inotify on Steam's user directories, read through held directory
//! handles); tests drive a channel-backed fake.

use std::collections::{BTreeSet, HashSet};
use std::future::Future;
use std::io;
use std::os::fd::{AsFd, AsRawFd, RawFd};
use std::path::Path;
use std::sync::Arc;

use crosshook_core::fs_util::PinnedRoot;
use crosshook_core::steam::{
    read_running_app_ids, steam_registry_dirs, RunningAppsError, STEAM_REGISTRY_FILE_NAME,
};
use nix::errno::Errno;
use nix::sys::inotify::{AddWatchFlags, InitFlags, Inotify, WatchDescriptor};
use tokio::io::unix::AsyncFd;

/// Reads the running App IDs now: `None` when the state cannot be told (a
/// read failed), which leaves the tracked sessions as they are. Blocking
/// (small file reads); the watch runs it off the async workers.
pub(crate) type RunningAppsReader = Arc<dyn Fn() -> Option<BTreeSet<String>> + Send + Sync>;

/// A source of "Steam's running apps may have changed" events.
pub(crate) trait RunningAppsSource: Send + 'static {
    /// Resolves at the next possible change. The first call resolves at once
    /// (the initial read). An error ends the watch.
    fn changed(&mut self) -> impl Future<Output = io::Result<()>> + Send;

    /// The reader for the current state.
    fn reader(&self) -> RunningAppsReader;
}

/// Watch mask on each Steam user directory: a finished write or a rename
/// into place of `registry.vdf`. `IN_IGNORED` (the watch was removed, e.g.
/// the file system was unmounted) is always delivered. A removed directory
/// stays alive through the held handle, so it simply never wakes the watch.
const WATCH_MASK: AddWatchFlags = AddWatchFlags::IN_CLOSE_WRITE
    .union(AddWatchFlags::IN_MOVED_TO)
    .union(AddWatchFlags::IN_ONLYDIR);

/// [`Inotify`] for [`AsyncFd`], which needs `AsRawFd`.
struct InotifyFd(Inotify);

impl AsRawFd for InotifyFd {
    fn as_raw_fd(&self) -> RawFd {
        self.0.as_fd().as_raw_fd()
    }
}

/// inotify on every Steam user directory that exists, reading
/// `registry.vdf` beneath held handles. The task sleeps on the inotify fd
/// between Steam's writes: no timer, no wakeup while idle.
pub(crate) struct RegistryVdfSource {
    inotify: AsyncFd<InotifyFd>,
    watches: HashSet<WatchDescriptor>,
    roots: Arc<Vec<PinnedRoot>>,
    primed: bool,
}

impl RegistryVdfSource {
    /// Watches the Steam user directories under `home` that exist.
    ///
    /// # Errors
    /// [`io::ErrorKind::NotFound`] when no Steam directory exists; the
    /// inotify or watch error otherwise. Messages are path-free. Must run
    /// inside a Tokio runtime (the fd is registered with its reactor).
    pub(crate) fn open(home: &Path) -> io::Result<Self> {
        let mut roots: Vec<PinnedRoot> = Vec::new();
        for dir in steam_registry_dirs(home) {
            let Ok(root) = PinnedRoot::open(&dir) else {
                continue;
            };
            if roots.iter().all(|seen| seen.path() != root.path()) {
                roots.push(root);
            }
        }
        if roots.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "no Steam directory found",
            ));
        }
        let inotify = Inotify::init(InitFlags::IN_CLOEXEC | InitFlags::IN_NONBLOCK)?;
        let mut watches = HashSet::new();
        for root in &roots {
            // The magic link resolves to the held directory itself, so the
            // watch cannot land on a directory swapped in at the same path.
            let held = format!("/proc/self/fd/{}", root.as_fd().as_raw_fd());
            watches.insert(inotify.add_watch(held.as_str(), WATCH_MASK)?);
        }
        // SAFETY: `InotifyFd` owns the descriptor and returns the same open
        // fd for as long as the `AsyncFd` holds it.
        let inotify = unsafe { AsyncFd::register(InotifyFd(inotify)) }.map_err(io::Error::from)?;
        Ok(Self {
            inotify,
            watches,
            roots: Arc::new(roots),
            primed: false,
        })
    }

    /// Whether one batch of events names `registry.vdf`; drops watches the
    /// kernel removed.
    fn absorb(&mut self, events: Vec<nix::sys::inotify::InotifyEvent>) -> bool {
        let mut relevant = false;
        for event in events {
            if event.mask.contains(AddWatchFlags::IN_IGNORED) {
                self.watches.remove(&event.wd);
            } else if event.mask.contains(AddWatchFlags::IN_Q_OVERFLOW) {
                // Events were dropped: one of them may have been ours.
                relevant = true;
            } else if event
                .name
                .as_deref()
                .is_some_and(|name| name == STEAM_REGISTRY_FILE_NAME)
            {
                relevant = true;
            }
        }
        relevant
    }
}

impl RunningAppsSource for RegistryVdfSource {
    async fn changed(&mut self) -> io::Result<()> {
        if !self.primed {
            self.primed = true;
            return Ok(());
        }
        loop {
            let mut guard = self.inotify.readable().await?;
            match guard.get_inner().0.read_events() {
                Ok(events) => {
                    let relevant = self.absorb(events);
                    if self.watches.is_empty() {
                        return Err(io::Error::other("Steam directories were removed"));
                    }
                    if relevant {
                        return Ok(());
                    }
                }
                Err(Errno::EAGAIN) => guard.clear_ready(),
                Err(Errno::EINTR) => {}
                Err(errno) => return Err(errno.into()),
            }
        }
    }

    fn reader(&self) -> RunningAppsReader {
        let roots = Arc::clone(&self.roots);
        Arc::new(move || read_all(&roots))
    }
}

/// Union of every root's running apps. A root without `registry.vdf` adds
/// nothing; any other failure makes the state unknown.
fn read_all(roots: &[PinnedRoot]) -> Option<BTreeSet<String>> {
    let mut running = BTreeSet::new();
    for root in roots {
        match read_running_app_ids(root) {
            Ok(ids) => running.extend(ids),
            Err(RunningAppsError::Missing) => {}
            Err(error) => {
                tracing::debug!(%error, "external game watch: Steam state unreadable");
                return None;
            }
        }
    }
    Some(running)
}
