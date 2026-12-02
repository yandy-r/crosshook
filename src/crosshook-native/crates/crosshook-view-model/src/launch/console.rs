//! The console drawer's model (Classic `ConsoleDrawer.tsx` and `ConsoleView.tsx`): which
//! launch sessions it shows, which stream tab is selected, and whether the drawer is
//! collapsed.
//!
//! The lines themselves live in one bounded ring per session in the UI (the virtualized log
//! view); this model decides which rings exist. Game and trainer output are kept apart by
//! session id, never by arrival order: each session belongs to exactly one tab, chosen from
//! its kind when it attaches, so a trainer line can never land in the game stream (Classic's
//! `launch-log` carried no session id and mixed them).
//!
//! - **Bounded.** Each tab keeps its latest session only. Attaching a newer session of the
//!   same kind evicts the older one ([`ConsoleEffect::Evict`]), so at most two rings exist.
//! - **Stream status.** A session is live until its `Exited` event. A stream that ends without
//!   one (the source errored) is marked lost: the UI shows an inline error row and the session
//!   itself keeps running.
//! - **Collapse.** Only the user's toggle changes or persists the collapsed state
//!   ([`ConsoleEffect::PersistCollapsed`]). A launch leaves the drawer as the user left it
//!   and the status line reports the new session: Classic keeps the drawer collapsed after
//!   log output arrives (`smoke.spec.ts`), so the saved preference is never overridden.
//!
//! The collapsed preference is TOML (`[ui.panes.console]`); everything else is runtime-only.

use crate::library::{SessionId, SessionKind};
use crate::ViewModel;

/// A console tab: one stream per session kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ConsoleTab {
    /// Game output.
    #[default]
    Game,
    /// Trainer output.
    Trainer,
}

impl ConsoleTab {
    /// Both tabs, in display order.
    pub const ALL: [ConsoleTab; 2] = [ConsoleTab::Game, ConsoleTab::Trainer];

    /// The tab a session of `kind` writes to.
    #[must_use]
    pub const fn of(kind: SessionKind) -> Self {
        match kind {
            SessionKind::Game => Self::Game,
            SessionKind::Trainer => Self::Trainer,
        }
    }

    /// Display label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Game => "Game",
            Self::Trainer => "Trainer",
        }
    }
}

/// Whether a session's stream still delivers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamStatus {
    /// Output may still arrive.
    Live,
    /// The child exited.
    Exited {
        /// Exit code, when it exited normally.
        code: Option<i32>,
        /// Terminating signal, when killed by one.
        signal: Option<i32>,
    },
    /// The stream ended without an exit event (the log source failed); the session itself
    /// may still run.
    Lost,
}

/// One session shown by the console.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsoleSession {
    /// Registry id.
    pub id: SessionId,
    /// Profile it belongs to.
    pub profile: String,
    /// Stream state.
    pub status: StreamStatus,
}

/// Inputs of [`ConsoleModel`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsoleIntent {
    /// A launch session's stream was attached.
    Attached {
        /// Registry id.
        id: SessionId,
        /// Game or trainer.
        kind: SessionKind,
        /// Profile name.
        profile: String,
    },
    /// The session's `Exited` event arrived.
    Exited {
        /// Registry id.
        id: SessionId,
        /// Exit code.
        code: Option<i32>,
        /// Terminating signal.
        signal: Option<i32>,
    },
    /// The session's stream ended (after `Exited`, or without one when the source failed).
    StreamEnded(SessionId),
    /// The user picked a tab.
    SelectTab(ConsoleTab),
    /// The user collapsed (`true`) or expanded the drawer.
    SetCollapsed(bool),
}

/// What the UI does for the console.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsoleEffect {
    /// Drop the ring buffer of an evicted session.
    Evict(SessionId),
    /// Save the collapsed preference.
    PersistCollapsed(bool),
}

/// The console's sessions, tab and collapse state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConsoleModel {
    game: Option<ConsoleSession>,
    trainer: Option<ConsoleSession>,
    tab: ConsoleTab,
    collapsed: bool,
}

impl ConsoleModel {
    /// A console with the saved collapsed preference.
    #[must_use]
    pub fn new(collapsed: bool) -> Self {
        Self {
            collapsed,
            ..Self::default()
        }
    }

    /// The selected tab.
    #[must_use]
    pub fn tab(&self) -> ConsoleTab {
        self.tab
    }

    /// Whether the drawer is collapsed.
    #[must_use]
    pub fn is_collapsed(&self) -> bool {
        self.collapsed
    }

    /// The session shown on `tab`.
    #[must_use]
    pub fn session(&self, tab: ConsoleTab) -> Option<&ConsoleSession> {
        match tab {
            ConsoleTab::Game => self.game.as_ref(),
            ConsoleTab::Trainer => self.trainer.as_ref(),
        }
    }

    /// The tab that shows session `id`, if any.
    #[must_use]
    pub fn tab_of(&self, id: &SessionId) -> Option<ConsoleTab> {
        ConsoleTab::ALL
            .into_iter()
            .find(|&tab| self.session(tab).is_some_and(|s| &s.id == id))
    }

    /// One status line for the status bar and the drawer header.
    #[must_use]
    pub fn status_text(&self) -> String {
        let parts: Vec<String> = ConsoleTab::ALL
            .into_iter()
            .filter_map(|tab| {
                let session = self.session(tab)?;
                Some(format!("{} {}", tab.label(), status_phrase(session.status)))
            })
            .collect();
        if parts.is_empty() {
            "No game running".to_owned()
        } else {
            parts.join(" · ")
        }
    }

    fn slot(&mut self, tab: ConsoleTab) -> &mut Option<ConsoleSession> {
        match tab {
            ConsoleTab::Game => &mut self.game,
            ConsoleTab::Trainer => &mut self.trainer,
        }
    }

    fn find_mut(&mut self, id: &SessionId) -> Option<&mut ConsoleSession> {
        let tab = self.tab_of(id)?;
        self.slot(tab).as_mut()
    }
}

fn status_phrase(status: StreamStatus) -> String {
    match status {
        StreamStatus::Live => "running".to_owned(),
        StreamStatus::Exited {
            code: Some(code), ..
        } => format!("exited ({code})"),
        StreamStatus::Exited {
            signal: Some(signal),
            ..
        } => format!("ended by signal {signal}"),
        StreamStatus::Exited { .. } => "exited".to_owned(),
        StreamStatus::Lost => "output unavailable".to_owned(),
    }
}

impl ViewModel for ConsoleModel {
    type Intent = ConsoleIntent;
    type Effect = ConsoleEffect;

    fn reduce(&mut self, intent: ConsoleIntent) -> Vec<ConsoleEffect> {
        match intent {
            ConsoleIntent::Attached { id, kind, profile } => {
                let tab = ConsoleTab::of(kind);
                let session = ConsoleSession {
                    id: id.clone(),
                    profile,
                    status: StreamStatus::Live,
                };
                let old = self.slot(tab).replace(session);
                self.tab = tab;
                old.filter(|old| old.id != id)
                    .map(|old| ConsoleEffect::Evict(old.id))
                    .into_iter()
                    .collect()
            }
            ConsoleIntent::Exited { id, code, signal } => {
                if let Some(session) = self.find_mut(&id) {
                    session.status = StreamStatus::Exited { code, signal };
                }
                Vec::new()
            }
            ConsoleIntent::StreamEnded(id) => {
                if let Some(session) = self.find_mut(&id) {
                    if session.status == StreamStatus::Live {
                        session.status = StreamStatus::Lost;
                    }
                }
                Vec::new()
            }
            ConsoleIntent::SelectTab(tab) => {
                self.tab = tab;
                Vec::new()
            }
            ConsoleIntent::SetCollapsed(collapsed) => {
                if self.collapsed == collapsed {
                    return Vec::new();
                }
                self.collapsed = collapsed;
                vec![ConsoleEffect::PersistCollapsed(collapsed)]
            }
        }
    }
}

#[cfg(test)]
mod tests;
