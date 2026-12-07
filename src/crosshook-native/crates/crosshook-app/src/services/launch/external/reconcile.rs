//! Turns Steam's running App IDs into registry sessions.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use crosshook_core::launch::{
    session_profile_key_for_name, LaunchSessionRegistry, SessionId, SessionKind, TeardownReason,
};
use tokio::sync::broadcast;

use super::super::finalizer::cascade_linked_children;

/// One external game session.
#[derive(Debug)]
struct Tracked {
    session_id: SessionId,
}

/// The external game sessions this watch registered, by Steam App ID.
///
/// - An App ID Steam reports as running gets a game session for the profile
///   it maps to, unless that profile already has a game session (CrossHook
///   launched it, or another App ID of the watch covers it).
/// - When Steam stops reporting it, the session is deregistered with no exit
///   status and its linked trainers get `LinkedSessionExit`.
/// - A session cancelled through the registry (a user reset, which also
///   signals the profile's trainers) is deregistered at once, without a
///   cascade, and its App ID is suppressed until Steam reports
///   it stopped, so a game still running is not re-added right away.
///
/// It never signals or kills anything.
pub(super) struct ExternalSessions {
    registry: Arc<LaunchSessionRegistry>,
    tracked: HashMap<String, Tracked>,
    suppressed: HashSet<String>,
}

impl ExternalSessions {
    pub(super) fn new(registry: Arc<LaunchSessionRegistry>) -> Self {
        Self {
            registry,
            tracked: HashMap::new(),
            suppressed: HashSet::new(),
        }
    }

    /// Running App IDs neither tracked nor suppressed: the ones a profile
    /// lookup is needed for (they are re-checked on every read, so a game
    /// whose CrossHook session ended, or whose profile appeared, while Steam
    /// still runs it is picked up at Steam's next write). Empty means no
    /// lookup.
    pub(super) fn untracked<'a>(&self, running: &'a BTreeSet<String>) -> Vec<&'a str> {
        running
            .iter()
            .filter(|id| !self.tracked.contains_key(*id) && !self.suppressed.contains(*id))
            .map(String::as_str)
            .collect()
    }

    /// Applies one read of Steam's state. `profiles` maps App IDs to profile
    /// names (only needed for [`Self::untracked`] ids). Returns the cancel
    /// receivers of the sessions it registered.
    pub(super) fn apply(
        &mut self,
        running: &BTreeSet<String>,
        profiles: &HashMap<String, String>,
    ) -> Vec<(SessionId, broadcast::Receiver<TeardownReason>)> {
        let stopped: Vec<String> = self
            .tracked
            .keys()
            .filter(|id| !running.contains(*id))
            .cloned()
            .collect();
        for app_id in stopped {
            if let Some(tracked) = self.tracked.remove(&app_id) {
                self.end(tracked.session_id);
            }
        }
        self.suppressed.retain(|id| running.contains(id));

        let mut registered = Vec::new();
        for app_id in self.untracked(running) {
            let Some(profile) = profiles.get(app_id) else {
                continue;
            };
            let key = session_profile_key_for_name(Some(profile));
            let Some((session_id, cancel)) = self
                .registry
                .register_if_no_session_of_kind(SessionKind::Game, key)
            else {
                continue;
            };
            tracing::info!(
                %session_id,
                "external game watch: Steam game started outside CrossHook"
            );
            registered.push((app_id.to_string(), session_id, cancel));
        }
        registered
            .into_iter()
            .map(|(app_id, session_id, cancel)| {
                self.tracked.insert(app_id, Tracked { session_id });
                (session_id, cancel)
            })
            .collect()
    }

    /// A registered session's cancel channel fired (a reset) or closed.
    /// Ends the session and suppresses its App ID; unknown ids (already
    /// ended) are ignored.
    pub(super) fn cancelled(&mut self, session_id: SessionId) {
        let Some(app_id) = self.tracked.iter().find_map(|(app_id, tracked)| {
            (tracked.session_id == session_id).then(|| app_id.clone())
        }) else {
            return;
        };
        self.tracked.remove(&app_id);
        self.suppressed.insert(app_id);
        // The reset already signalled the profile's trainers directly; a
        // cascade on top would signal them twice.
        self.registry.deregister(session_id);
    }

    /// Ends every tracked session (the watch stopped).
    pub(super) fn end_all(&mut self) {
        for (_, tracked) in std::mem::take(&mut self.tracked) {
            self.end(tracked.session_id);
        }
        self.suppressed.clear();
    }

    fn end(&self, session_id: SessionId) {
        if self.registry.deregister_with_exit(session_id, None, None) {
            tracing::info!(%session_id, "external game watch: Steam game stopped");
        }
        cascade_linked_children(&self.registry, session_id);
    }
}
