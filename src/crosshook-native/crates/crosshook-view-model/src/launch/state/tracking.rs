//! Session tracking of the launch state machine: own-session stream events,
//! registry events, and the derived "game still runs" check.

use super::{exited, idle_status, LaunchEffect, LaunchFeedback, LaunchState, LaunchStatus};
use super::{GameTracking, SessionUpdate, TrainerState};
use crate::launch::LaunchAction;
use crate::library::{SessionEvent, SessionId};

impl LaunchState {
    pub(super) fn session_update(&mut self, session: &SessionId, update: SessionUpdate) {
        match update {
            SessionUpdate::Diagnostic { summary } => {
                if self.exited_game.as_ref() == Some(session) {
                    // The game exited under a pending trainer step: its
                    // diagnostic still belongs to the panel.
                    self.game_diagnostic = Some(summary.clone());
                    // A launch error or block of the trainer step stays visible.
                    if matches!(self.feedback, None | Some(LaunchFeedback::Diagnostic(_))) {
                        self.feedback = Some(LaunchFeedback::Diagnostic(summary));
                    }
                    return;
                }
                if self.is_pending() && !self.owns_game(session) && !self.owns_trainer(session) {
                    self.early.diagnostic(session, summary);
                    return;
                }
                if self.owns_game(session) {
                    self.game_diagnostic = Some(summary.clone());
                    if let LaunchStatus::Exited { diagnostic, .. } = &mut self.status {
                        *diagnostic = Some(summary.clone());
                    }
                }
                if self.owns_game(session) || self.owns_trainer(session) {
                    self.feedback = Some(LaunchFeedback::Diagnostic(summary));
                }
            }
            SessionUpdate::Exited { code, signal } => self.session_exited(session, code, signal),
        }
    }

    /// Whether `session` is the own game session, running or exited.
    pub(super) fn owns_game(&self, session: &SessionId) -> bool {
        match &self.status {
            LaunchStatus::Running {
                game: GameTracking::Own { session: own, .. },
                ..
            }
            | LaunchStatus::Exited {
                session: Some(own), ..
            } => own == session,
            _ => false,
        }
    }

    /// Whether `session` is the own trainer session, running or exited.
    pub(super) fn owns_trainer(&self, session: &SessionId) -> bool {
        matches!(
            &self.status,
            LaunchStatus::Running {
                trainer: TrainerState::Running { session: own } | TrainerState::Exited { session: own, .. },
                ..
            } if own == session
        )
    }

    pub(super) fn session_exited(
        &mut self,
        session: &SessionId,
        code: Option<i32>,
        signal: Option<i32>,
    ) {
        if self.exited_game.as_ref() == Some(session) {
            // Its exit was already handled when the trainer step took over.
            return;
        }
        if self.is_pending() && !self.owns_game(session) && !self.owns_trainer(session) {
            self.early.exited(session, code, signal);
            return;
        }
        match &mut self.status {
            LaunchStatus::Running { game, trainer } => {
                if matches!(game, GameTracking::Own { session: own, .. } if own == session) {
                    self.game_exited(Some(session.clone()), code, signal);
                } else if matches!(trainer, TrainerState::Running { session: own } if own == session)
                {
                    if matches!(
                        game,
                        GameTracking::Profile {
                            observed: false,
                            ..
                        }
                    ) {
                        // A trainer launched without a game: nothing is left running.
                        self.status = idle_status(&self.context);
                    } else {
                        *trainer = TrainerState::Exited {
                            session: session.clone(),
                            code,
                            signal,
                        };
                    }
                } else if let TrainerState::Exited {
                    session: own,
                    code: own_code,
                    signal: own_signal,
                } = trainer
                {
                    if own == session {
                        // The registry exit came first; the stream adds the status.
                        *own_code = own_code.or(code);
                        *own_signal = own_signal.or(signal);
                    }
                }
            }
            LaunchStatus::Exited {
                session: Some(own),
                code: own_code,
                signal: own_signal,
                ..
            } if own == session => {
                // The registry exit came first; the stream adds the status.
                *own_code = own_code.or(code);
                *own_signal = own_signal.or(signal);
            }
            _ => {}
        }
    }

    pub(super) fn registry(&mut self, event: SessionEvent) -> Vec<LaunchEffect> {
        let exited_id = match &event {
            SessionEvent::Exited { session_id, .. } => Some(session_id.clone()),
            _ => None,
        };
        let request = self.running.apply(event);
        if let Some(session) = exited_id {
            self.session_exited(&session, None, None);
        }
        self.track_game();
        request
            .map(|token| vec![LaunchEffect::RequestSessionSnapshot { token }])
            .unwrap_or_default()
    }

    /// Whether a game session of the selected profile runs, other than the
    /// own game that exited under a pending trainer step (the registry can
    /// still list it after its stream exit).
    pub(super) fn profile_game_tracked(&self) -> bool {
        self.profile_game_running()
            && !self
                .exited_game
                .as_ref()
                .is_some_and(|session| self.running.is_live(session))
    }

    /// Re-derives whether the tracked game still runs after a registry
    /// change: a game seen live and now gone has exited.
    pub(super) fn track_game(&mut self) {
        if !self.running.is_synced() {
            return;
        }
        let profile_running = self.profile_game_tracked();
        let LaunchStatus::Running { game, trainer } = &mut self.status else {
            return;
        };
        let unlinked_trainer = matches!(
            game,
            GameTracking::Profile {
                trainer_linked: false,
                ..
            }
        ) && matches!(trainer, TrainerState::Running { .. });
        let (live, observed) = match game {
            GameTracking::Own { session, observed } => (self.running.is_live(session), observed),
            GameTracking::Profile { observed, .. } => (profile_running, observed),
        };
        if live {
            *observed = true;
            return;
        }
        if *observed && unlinked_trainer {
            // The game was started after the trainer and is not its parent:
            // the trainer keeps running on its own.
            *observed = false;
            return;
        }
        if *observed {
            let session = match game {
                GameTracking::Own { session, .. } => Some(session.clone()),
                GameTracking::Profile { .. } => None,
            };
            self.game_exited(session, None, None);
        }
    }

    /// The tracked game ended. A trainer step still in flight keeps going
    /// as a top-level trainer launch, so its result is adopted as an
    /// unlinked, profile-tracked trainer (the registry links a trainer only
    /// at registration, and this one registers after the game is gone); a
    /// reset or a profile switch still discards it through the generation.
    /// Otherwise the panel shows the game's exit. The handed-over step keeps
    /// the game's diagnostic as feedback but not its exit code or signal.
    fn game_exited(&mut self, session: Option<SessionId>, code: Option<i32>, signal: Option<i32>) {
        let pending = match &self.status {
            LaunchStatus::Running {
                trainer: TrainerState::Validating,
                ..
            } => Some(LaunchStatus::Validating {
                action: LaunchAction::Trainer,
            }),
            LaunchStatus::Running {
                trainer: TrainerState::Starting,
                ..
            } => Some(LaunchStatus::Starting {
                action: LaunchAction::Trainer,
            }),
            _ => None,
        };
        let diagnostic = self.game_diagnostic.clone();
        match pending {
            Some(status) => {
                self.status = status;
                self.exited_game = session;
                // `Exited` would have shown the game's diagnostic; keep it visible.
                if self.feedback.is_none() {
                    self.feedback = diagnostic.map(LaunchFeedback::Diagnostic);
                }
            }
            None => self.status = exited(session, code, signal, diagnostic),
        }
    }
}
