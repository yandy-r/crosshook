//! Detects Steam games started outside CrossHook, without polling.
//!
//! The Steam client records which apps run in its `registry.vdf`
//! (`apps/<App ID>/Running`) and rewrites the file when a game starts or
//! stops. The watch sleeps on an inotify descriptor for Steam's user
//! directories ([`RegistryVdfSource`]) and re-reads the file only when Steam
//! rewrote it, so it has no timer and no wakeup while nothing changes.
//! [`ExternalSessions`] maps each running App ID to its profile and
//! registers a game session in the service's [`LaunchSessionRegistry`]: both
//! UIs then get the usual `launch-session-changed` events and snapshot
//! (Currently Playing, launch gating, trainer linking) with no new IPC.
//!
//! Why not the alternatives (YAN-1799): the netlink proc connector needs
//! `CAP_NET_ADMIN` in the initial user and PID namespace (never under
//! Flatpak); a pidfd needs the game's PID first and the Flatpak sandbox
//! cannot see host PIDs; fanotify needs `CAP_SYS_ADMIN` for useful marks; a
//! `/proc` or host `ps` rescan is a poll.
//!
//! Scope and limits: games started from the Steam client (native or Flatpak
//! Steam) whose App ID a profile uses (`steam.app_id`, else
//! `runtime.steam_app_id`; several profiles: the alphabetically first). The
//! profile mapping is read when a new App ID appears. Without a Steam
//! directory or inotify the watch is off and CrossHook behaves as before.
//! The state is runtime-only. Nothing is signalled or killed.
//!
//! [`LaunchSessionRegistry`]: crosshook_core::launch::LaunchSessionRegistry

mod reconcile;
mod source;

#[cfg(test)]
mod tests;

use std::collections::{BTreeSet, HashMap};

use crosshook_core::launch::SessionId;
use crosshook_core::profile::steam_import::profiles_by_steam_app_id;
use tokio::task::JoinSet;

use super::{run_blocking, LaunchService};
use reconcile::ExternalSessions;
pub(crate) use source::RegistryVdfSource;
#[cfg(test)]
pub(super) use source::RunningAppsReader;
pub(super) use source::RunningAppsSource;

impl LaunchService {
    /// Runs the external-game watch over `source` until the source fails
    /// (then every external session it registered ends). Cancel it by
    /// dropping the future (app shutdown).
    pub(crate) async fn watch_external_games(&self, mut source: impl RunningAppsSource) {
        let mut sessions = ExternalSessions::new(self.registry.clone());
        let mut cancels: JoinSet<SessionId> = JoinSet::new();
        let reader = source.reader();
        let mut last: Option<BTreeSet<String>> = None;
        loop {
            tokio::select! {
                biased;
                Some(joined) = cancels.join_next() => {
                    if let Ok(session_id) = joined {
                        sessions.cancelled(session_id);
                    }
                }
                changed = source.changed() => {
                    if let Err(error) = changed {
                        tracing::warn!(%error, "external game watch stopped");
                        break;
                    }
                    let read = reader.clone();
                    let Ok(Some(running)) = run_blocking(move || Ok(read())).await else {
                        continue;
                    };
                    if last.as_ref() == Some(&running) {
                        continue;
                    }
                    let profiles = self.profiles_for(&sessions, &running).await;
                    for (session_id, mut cancel) in sessions.apply(&running, &profiles) {
                        cancels.spawn(async move {
                            // A reset sends a reason; our own deregister closes it.
                            let _ = cancel.recv().await;
                            session_id
                        });
                    }
                    last = Some(running);
                }
            }
        }
        cancels.abort_all();
        sessions.end_all();
    }

    /// The App ID → profile map, read only when an untracked App ID runs.
    async fn profiles_for(
        &self,
        sessions: &ExternalSessions,
        running: &BTreeSet<String>,
    ) -> HashMap<String, String> {
        if sessions.untracked(running).is_empty() {
            return HashMap::new();
        }
        let store = self.profiles.clone();
        run_blocking(move || Ok(profiles_by_steam_app_id(&store)))
            .await
            .unwrap_or_default()
    }
}
