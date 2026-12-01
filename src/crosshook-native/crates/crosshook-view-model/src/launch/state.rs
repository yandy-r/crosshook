//! Launch state machine (`useLaunchState.ts`): what the launch panel shows
//! and which launch step runs next.
//!
//! ```text
//! Idle/Ready ─launch─▶ Validating ─ok─▶ Starting ─session─▶ Running{game, trainer} ─exit─▶ Exited
//!                          │ issue           │ error
//!                          ▼                 ▼
//!                       Blocked{issues}   Ready (runtime feedback)
//! ```
//!
//! The machine is fed only by results of its own effects, by the events of
//! its own launch sessions (`LaunchEvent`s, mapped to [`SessionUpdate`]) and
//! by session-registry events ([`SessionEvent`]). Nothing polls: game exit
//! comes from the registry or the session stream, whichever arrives first.
//!
//! Every launch and every reset bumps the generation; a result carrying an
//! older generation is ignored, so a late launch result never resurrects
//! state the user reset (Classic `launchGenerationRef`).

use std::collections::VecDeque;

use super::preview::{Severity, ValidationIssue};
use super::{LaunchAction, LaunchPhase};
use crate::library::{RunningProfiles, SessionId};
use crate::ViewModel;

mod text;
mod tracking;
mod types;

pub use types::{
    GameTracking, LaunchContext, LaunchEffect, LaunchFeedback, LaunchIntent, LaunchStatus,
    SessionUpdate, TrainerState, ValidationOutcome,
};

/// Most early session exits remembered while a launch is pending.
const MAX_EARLY_EXITS: usize = 64;

/// The launch panel's state machine.
#[derive(Debug, Clone)]
pub struct LaunchState {
    context: LaunchContext,
    status: LaunchStatus,
    feedback: Option<LaunchFeedback>,
    generation: u64,
    running: RunningProfiles,
    /// Diagnostic summary of the own game session, kept for [`LaunchStatus::Exited`].
    game_diagnostic: Option<String>,
    /// Sessions that exited while a launch was pending: an own session can
    /// exit before its `Started` result is applied.
    early_exits: VecDeque<SessionId>,
}

impl LaunchState {
    /// A machine for `context`, with nothing launched.
    #[must_use]
    pub fn new(context: LaunchContext) -> Self {
        Self {
            status: idle_status(&context),
            context,
            feedback: None,
            generation: 0,
            running: RunningProfiles::default(),
            game_diagnostic: None,
            early_exits: VecDeque::new(),
        }
    }

    /// The current state.
    #[must_use]
    pub fn status(&self) -> &LaunchStatus {
        &self.status
    }

    /// The current context.
    #[must_use]
    pub fn context(&self) -> &LaunchContext {
        &self.context
    }

    /// The message for the last launch attempt.
    #[must_use]
    pub fn feedback(&self) -> Option<&LaunchFeedback> {
        self.feedback.as_ref()
    }

    /// The current generation.
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// The live phase the pipeline overlays.
    #[must_use]
    pub fn phase(&self) -> LaunchPhase {
        match &self.status {
            LaunchStatus::Idle
            | LaunchStatus::Ready
            | LaunchStatus::Blocked { .. }
            | LaunchStatus::Exited { .. } => LaunchPhase::Idle,
            LaunchStatus::Validating { action } | LaunchStatus::Starting { action } => match action
            {
                LaunchAction::Game => LaunchPhase::GameLaunching,
                LaunchAction::Trainer => LaunchPhase::TrainerLaunching,
            },
            LaunchStatus::Running { trainer, .. } => match trainer {
                TrainerState::NotStarted | TrainerState::Exited { .. } => {
                    LaunchPhase::WaitingForTrainer
                }
                TrainerState::Validating | TrainerState::Starting => LaunchPhase::TrainerLaunching,
                TrainerState::Unavailable | TrainerState::Running { .. } => {
                    LaunchPhase::SessionActive
                }
            },
        }
    }

    /// Whether a launch step is in flight.
    #[must_use]
    pub fn is_busy(&self) -> bool {
        matches!(
            self.phase(),
            LaunchPhase::GameLaunching | LaunchPhase::TrainerLaunching
        )
    }

    /// Whether the registry holds the own game session or any game session
    /// of the selected profile.
    #[must_use]
    pub fn is_game_running(&self) -> bool {
        let own = match &self.status {
            LaunchStatus::Running {
                game: GameTracking::Own { session, .. },
                ..
            } => self.running.is_live(session),
            _ => false,
        };
        own || self.profile_game_running()
    }

    /// Whether the game may launch now.
    #[must_use]
    pub fn can_launch_game(&self) -> bool {
        self.context.has_request && self.phase() == LaunchPhase::Idle && !self.is_game_running()
    }

    /// Whether the trainer may launch now.
    #[must_use]
    pub fn can_launch_trainer(&self) -> bool {
        self.context.has_request
            && self.context.is_two_step()
            && matches!(
                self.phase(),
                LaunchPhase::Idle | LaunchPhase::WaitingForTrainer
            )
    }

    /// The post-exit diagnostic summary of the own game, if any.
    #[must_use]
    pub fn diagnostic(&self) -> Option<&str> {
        match &self.feedback {
            Some(LaunchFeedback::Diagnostic(summary)) => Some(summary),
            _ => None,
        }
    }

    fn profile_game_running(&self) -> bool {
        !self.context.profile_name.is_empty() && self.running.contains(&self.context.profile_name)
    }

    fn reset(&mut self) {
        self.generation += 1;
        self.status = idle_status(&self.context);
        self.feedback = None;
        self.game_diagnostic = None;
        self.early_exits.clear();
    }

    fn begin(&mut self, action: LaunchAction) -> Vec<LaunchEffect> {
        self.generation += 1;
        self.feedback = None;
        if action == LaunchAction::Game {
            self.game_diagnostic = None;
        }
        self.early_exits.clear();
        let generation = self.generation;
        match (&mut self.status, action) {
            (LaunchStatus::Running { trainer, .. }, LaunchAction::Trainer) => {
                *trainer = TrainerState::Validating;
            }
            _ => self.status = LaunchStatus::Validating { action },
        }
        match action {
            LaunchAction::Trainer if !self.context.profile_name.is_empty() => {
                vec![LaunchEffect::CheckOfflineReadiness {
                    generation,
                    profile_name: self.context.profile_name.clone(),
                }]
            }
            _ => vec![LaunchEffect::Validate { generation, action }],
        }
    }

    /// The step in flight for `generation`, if it is current.
    fn pending(&self, generation: u64) -> Option<(LaunchAction, Step)> {
        if generation != self.generation {
            return None;
        }
        match &self.status {
            LaunchStatus::Validating { action } => Some((*action, Step::Validating)),
            LaunchStatus::Starting { action } => Some((*action, Step::Starting)),
            LaunchStatus::Running { trainer, .. } => match trainer {
                TrainerState::Validating => Some((LaunchAction::Trainer, Step::Validating)),
                TrainerState::Starting => Some((LaunchAction::Trainer, Step::Starting)),
                _ => None,
            },
            _ => None,
        }
    }

    /// Ends the pending `action` with `feedback`: back to waiting for the
    /// trainer when the game runs, else blocked or ready.
    fn fail(&mut self, action: LaunchAction, feedback: LaunchFeedback) {
        if let LaunchStatus::Running { trainer, .. } = &mut self.status {
            *trainer = TrainerState::NotStarted;
        } else if let LaunchFeedback::Validation(issue) = &feedback {
            self.status = LaunchStatus::Blocked {
                action,
                issues: vec![issue.clone()],
            };
        } else {
            self.status = idle_status(&self.context);
        }
        self.feedback = Some(feedback);
    }

    fn readiness_checked(
        &mut self,
        generation: u64,
        blocking: Option<Vec<String>>,
    ) -> Vec<LaunchEffect> {
        let Some((action, Step::Validating)) = self.pending(generation) else {
            return Vec::new();
        };
        if let Some(reasons) = blocking.filter(|r| !r.is_empty()) {
            let issue = ValidationIssue {
                message: format!("Offline readiness blocked: {}", reasons.join(", ")),
                severity: Severity::Fatal,
                code: None,
            };
            self.fail(action, LaunchFeedback::Validation(issue));
            return Vec::new();
        }
        vec![LaunchEffect::Validate { generation, action }]
    }

    fn validated(&mut self, generation: u64, outcome: ValidationOutcome) -> Vec<LaunchEffect> {
        let Some((action, Step::Validating)) = self.pending(generation) else {
            return Vec::new();
        };
        match outcome {
            ValidationOutcome::Passed => {
                match &mut self.status {
                    LaunchStatus::Running { trainer, .. } => *trainer = TrainerState::Starting,
                    status => *status = LaunchStatus::Starting { action },
                }
                vec![LaunchEffect::Start { generation, action }]
            }
            ValidationOutcome::Blocked(issues) => {
                if let LaunchStatus::Running { trainer, .. } = &mut self.status {
                    *trainer = TrainerState::NotStarted;
                    self.feedback = issues.first().cloned().map(LaunchFeedback::Validation);
                } else {
                    self.feedback = issues.first().cloned().map(LaunchFeedback::Validation);
                    self.status = LaunchStatus::Blocked { action, issues };
                }
                Vec::new()
            }
            ValidationOutcome::Failed(message) => {
                self.fail(action, LaunchFeedback::Runtime(message));
                Vec::new()
            }
        }
    }

    fn started(&mut self, generation: u64, result: Result<SessionId, String>) {
        let Some((action, Step::Starting)) = self.pending(generation) else {
            return;
        };
        let session = match result {
            Ok(session) => session,
            Err(message) => return self.fail(action, LaunchFeedback::Runtime(message)),
        };
        let exited_early = self.early_exits.contains(&session);
        self.early_exits.clear();
        match (action, &mut self.status) {
            (LaunchAction::Game, _) => {
                if exited_early {
                    self.status = exited(Some(session), None, None, None);
                    return;
                }
                let observed = self.running.is_live(&session);
                let trainer = if self.context.is_two_step() {
                    TrainerState::NotStarted
                } else {
                    TrainerState::Unavailable
                };
                self.status = LaunchStatus::Running {
                    game: GameTracking::Own { session, observed },
                    trainer,
                };
            }
            (LaunchAction::Trainer, LaunchStatus::Running { trainer, .. }) => {
                *trainer = if exited_early {
                    TrainerState::Exited {
                        code: None,
                        signal: None,
                    }
                } else {
                    TrainerState::Running { session }
                };
            }
            (LaunchAction::Trainer, _) => {
                let observed = self.profile_game_running();
                let trainer = if exited_early {
                    TrainerState::Exited {
                        code: None,
                        signal: None,
                    }
                } else {
                    TrainerState::Running { session }
                };
                self.status = LaunchStatus::Running {
                    game: GameTracking::Profile { observed },
                    trainer,
                };
            }
        }
    }

    fn set_context(&mut self, context: LaunchContext) {
        let switched = context.profile_name != self.context.profile_name;
        self.context = context;
        if switched {
            self.reset();
            return;
        }
        match self.status {
            LaunchStatus::Idle | LaunchStatus::Ready => self.status = idle_status(&self.context),
            _ => {}
        }
    }
}

impl ViewModel for LaunchState {
    type Intent = LaunchIntent;
    type Effect = LaunchEffect;

    fn reduce(&mut self, intent: LaunchIntent) -> Vec<LaunchEffect> {
        match intent {
            LaunchIntent::Mount => vec![LaunchEffect::RequestSessionSnapshot {
                token: self.running.request_snapshot(),
            }],
            LaunchIntent::SetContext(context) => {
                self.set_context(context);
                Vec::new()
            }
            LaunchIntent::LaunchGame if self.can_launch_game() => self.begin(LaunchAction::Game),
            LaunchIntent::LaunchTrainer if self.can_launch_trainer() => {
                self.begin(LaunchAction::Trainer)
            }
            LaunchIntent::LaunchGame | LaunchIntent::LaunchTrainer => Vec::new(),
            LaunchIntent::ReadinessChecked {
                generation,
                blocking_reasons,
            } => self.readiness_checked(generation, blocking_reasons),
            LaunchIntent::Validated {
                generation,
                outcome,
            } => self.validated(generation, outcome),
            LaunchIntent::Started { generation, result } => {
                self.started(generation, result);
                self.track_game();
                Vec::new()
            }
            LaunchIntent::Session { session, update } => {
                self.session_update(&session, update);
                Vec::new()
            }
            LaunchIntent::Registry(event) => self.registry(event),
            LaunchIntent::SessionSnapshot {
                token,
                sessions,
                seq,
            } => {
                if self.running.apply_snapshot(token, sessions, seq) {
                    self.track_game();
                }
                Vec::new()
            }
            LaunchIntent::Reset => {
                self.reset();
                Vec::new()
            }
            LaunchIntent::ResetSession => {
                let effects = if self.context.profile_name.is_empty() {
                    Vec::new()
                } else {
                    vec![LaunchEffect::ResetSessions {
                        profile_name: self.context.profile_name.clone(),
                    }]
                };
                self.reset();
                effects
            }
        }
    }
}

/// A launch step in flight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Validating,
    Starting,
}

fn idle_status(context: &LaunchContext) -> LaunchStatus {
    if context.has_request {
        LaunchStatus::Ready
    } else {
        LaunchStatus::Idle
    }
}

fn exited(
    session: Option<SessionId>,
    code: Option<i32>,
    signal: Option<i32>,
    diagnostic: Option<String>,
) -> LaunchStatus {
    LaunchStatus::Exited {
        session,
        code,
        signal,
        diagnostic,
    }
}

#[cfg(test)]
mod tests;
