//! Data types of the launch state machine: its context, states, intents and
//! effects.

use super::super::preview::ValidationIssue;
use super::super::{LaunchAction, LaunchMethod};
use crate::library::{RunningSession, SessionEvent, SessionId};

/// What the panel launches: the selected profile and whether a launch
/// request can be built for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchContext {
    /// Selected profile name, trimmed; empty for an unsaved profile.
    pub profile_name: String,
    /// Resolved launch method.
    pub method: LaunchMethod,
    /// Whether a launch request exists (the profile has the required paths).
    pub has_request: bool,
}

impl LaunchContext {
    /// A context for `profile_name` (trimmed here).
    #[must_use]
    pub fn new(profile_name: &str, method: LaunchMethod, has_request: bool) -> Self {
        Self {
            profile_name: profile_name.trim().to_owned(),
            method,
            has_request,
        }
    }

    /// Whether the launch has a second (trainer) step.
    #[must_use]
    pub fn is_two_step(&self) -> bool {
        self.method != LaunchMethod::Native
    }
}

/// How the running game is tracked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GameTracking {
    /// This panel's own game session.
    Own {
        /// Registry id of the session.
        session: SessionId,
        /// Whether the registry has shown it live.
        observed: bool,
    },
    /// Whatever game session the registry holds for the profile (after a
    /// reset dropped the own id, or a trainer launched without a game).
    Profile {
        /// Whether the registry has shown a profile game session live.
        observed: bool,
        /// Whether the trainer was linked to a running game when it
        /// started. The registry links trainers only at registration, so an
        /// unlinked trainer outlives a game that starts and exits later.
        trainer_linked: bool,
    },
}

/// Trainer sub-state of a running game, linked to its parent session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrainerState {
    /// Native launches have no trainer step.
    Unavailable,
    /// The game runs; the trainer has not started.
    NotStarted,
    /// The trainer launch is being checked.
    Validating,
    /// The trainer launch was accepted and is spawning.
    Starting,
    /// The trainer runs.
    Running {
        /// Registry id of the trainer session.
        session: SessionId,
    },
    /// The trainer exited (or was cancelled with its parent's linked
    /// children); it can be launched again.
    Exited {
        /// Registry id of the trainer session, kept so its remaining stream
        /// events (diagnostic, exit status) still apply after a registry
        /// exit arrived first.
        session: SessionId,
        /// Exit code, when known.
        code: Option<i32>,
        /// Terminating signal, when known.
        signal: Option<i32>,
    },
}

/// The launch state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchStatus {
    /// No launch request can be built.
    Idle,
    /// A launch request exists and nothing runs.
    Ready,
    /// A launch is being checked (offline readiness, then validation).
    Validating {
        /// What is launching.
        action: LaunchAction,
    },
    /// Validation blocked the launch.
    Blocked {
        /// What was launching.
        action: LaunchAction,
        /// The blocking issues.
        issues: Vec<ValidationIssue>,
    },
    /// The launch was accepted and the process is spawning.
    Starting {
        /// What is launching.
        action: LaunchAction,
    },
    /// A launched process runs.
    Running {
        /// The game session.
        game: GameTracking,
        /// The trainer sub-state.
        trainer: TrainerState,
    },
    /// The game exited.
    Exited {
        /// The game session, when the panel tracked its id.
        session: Option<SessionId>,
        /// Exit code, when known.
        code: Option<i32>,
        /// Terminating signal, when known.
        signal: Option<i32>,
        /// Post-exit diagnostic summary, if one arrived.
        diagnostic: Option<String>,
    },
}

/// The message the panel shows for the last launch attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchFeedback {
    /// The launch was blocked by this issue.
    Validation(ValidationIssue),
    /// The launch failed; sanitized message.
    Runtime(String),
    /// Post-exit diagnostic summary of an own session.
    Diagnostic(String),
}

/// Validation result of a launch request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidationOutcome {
    /// The request may launch.
    Passed,
    /// The request is blocked by these issues.
    Blocked(Vec<ValidationIssue>),
    /// Validation itself failed; sanitized message.
    Failed(String),
}

/// An event of one of this panel's own launch sessions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionUpdate {
    /// The post-exit diagnostic summary.
    Diagnostic {
        /// One-line summary.
        summary: String,
    },
    /// The child exited; always the last event of a session.
    Exited {
        /// Exit code, when it exited normally.
        code: Option<i32>,
        /// Terminating signal, when killed by one.
        signal: Option<i32>,
    },
}

/// Inputs of [`LaunchState`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchIntent {
    /// The panel was mounted: request the session snapshot.
    Mount,
    /// The selected profile, method or request changed. A different profile
    /// resets the launch (Classic resets on `profileId`).
    SetContext(LaunchContext),
    /// Launch the game (ignored unless [`LaunchState::can_launch_game`]).
    LaunchGame,
    /// Launch the trainer (ignored unless [`LaunchState::can_launch_trainer`]).
    LaunchTrainer,
    /// Result of [`LaunchEffect::CheckOfflineReadiness`]: the blocking
    /// reasons, or `None` when the check failed (the launch proceeds).
    ReadinessChecked {
        /// Generation of the effect.
        generation: u64,
        /// Blocking reasons; `None` when the check itself failed.
        blocking_reasons: Option<Vec<String>>,
    },
    /// Result of [`LaunchEffect::Validate`].
    Validated {
        /// Generation of the effect.
        generation: u64,
        /// The result.
        outcome: ValidationOutcome,
    },
    /// Result of [`LaunchEffect::Start`]: the new session, or a sanitized error.
    Started {
        /// Generation of the effect.
        generation: u64,
        /// The started session id, or the error message.
        result: Result<SessionId, String>,
    },
    /// An event of a launch session's stream.
    Session {
        /// The session the event belongs to.
        session: SessionId,
        /// The event.
        update: SessionUpdate,
    },
    /// A session-registry event (started, exited, resync).
    Registry(SessionEvent),
    /// Reply to [`LaunchEffect::RequestSessionSnapshot`].
    SessionSnapshot {
        /// Token of the request.
        token: u64,
        /// Live sessions.
        sessions: Vec<RunningSession>,
        /// Registry sequence the snapshot was taken at.
        seq: u64,
    },
    /// Forget the launch locally (Classic `reset`).
    Reset,
    /// Tear down the profile's sessions in the registry, then reset
    /// (Classic `resetLaunchSession`).
    ResetSession,
}

/// Service calls the bridge runs for [`LaunchState`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchEffect {
    /// Read the profile's offline readiness; reply with
    /// [`LaunchIntent::ReadinessChecked`].
    CheckOfflineReadiness {
        /// Generation to echo.
        generation: u64,
        /// Profile to check.
        profile_name: String,
    },
    /// Validate the launch request for `action`; reply with
    /// [`LaunchIntent::Validated`].
    Validate {
        /// Generation to echo.
        generation: u64,
        /// Game-only or trainer-only request.
        action: LaunchAction,
    },
    /// Start `action` through the launch service, subscribe to its session
    /// stream, and reply with [`LaunchIntent::Started`].
    Start {
        /// Generation to echo.
        generation: u64,
        /// Game-only or trainer-only request.
        action: LaunchAction,
    },
    /// Best-effort registry teardown of the profile's sessions; no reply.
    ResetSessions {
        /// Profile whose sessions end.
        profile_name: String,
    },
    /// Read the registry snapshot; reply with [`LaunchIntent::SessionSnapshot`].
    RequestSessionSnapshot {
        /// Token to echo.
        token: u64,
    },
}
