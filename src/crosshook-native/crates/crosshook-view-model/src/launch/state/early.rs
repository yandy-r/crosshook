//! Events of sessions seen while a launch is pending: an own session can
//! report its diagnostic and exit before its `Started` result is applied.

use std::collections::VecDeque;

use crate::library::SessionId;

/// Most sessions remembered while a launch is pending.
const MAX_EARLY_SESSIONS: usize = 64;

/// What one session reported before its `Started` result.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct EarlyEvents {
    /// Whether it exited.
    pub exited: bool,
    /// Exit code, when known.
    pub code: Option<i32>,
    /// Terminating signal, when known.
    pub signal: Option<i32>,
    /// Post-exit diagnostic summary.
    pub diagnostic: Option<String>,
}

/// Bounded per-session memory of [`EarlyEvents`], oldest evicted first.
#[derive(Debug, Clone, Default)]
pub(super) struct EarlySessions(VecDeque<(SessionId, EarlyEvents)>);

impl EarlySessions {
    fn entry(&mut self, session: &SessionId) -> &mut EarlyEvents {
        let index = match self.0.iter().position(|(id, _)| id == session) {
            Some(index) => index,
            None => {
                if self.0.len() == MAX_EARLY_SESSIONS {
                    self.0.pop_front();
                }
                self.0.push_back((session.clone(), EarlyEvents::default()));
                self.0.len() - 1
            }
        };
        &mut self.0[index].1
    }

    /// Records an exit; a later report fills in a missing code or signal.
    pub fn exited(&mut self, session: &SessionId, code: Option<i32>, signal: Option<i32>) {
        let events = self.entry(session);
        events.exited = true;
        events.code = events.code.or(code);
        events.signal = events.signal.or(signal);
    }

    /// Records a diagnostic summary.
    pub fn diagnostic(&mut self, session: &SessionId, summary: String) {
        self.entry(session).diagnostic = Some(summary);
    }

    /// Removes and returns what `session` reported.
    pub fn take(&mut self, session: &SessionId) -> Option<EarlyEvents> {
        let index = self.0.iter().position(|(id, _)| id == session)?;
        self.0.remove(index).map(|(_, events)| events)
    }

    /// Forgets everything.
    pub fn clear(&mut self) {
        self.0.clear();
    }
}
