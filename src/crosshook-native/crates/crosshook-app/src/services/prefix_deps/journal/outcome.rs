//! What a restore outcome does to the journal row, and what one recovery
//! attempt resulted in.

use crosshook_core::prefix_deps::PrefixVersionRestoreState;

use super::super::messages::{MSG_REPAIR_REQUIRED, MSG_RESTORE_FAILED};
use crate::{AppError, AppErrorKind};

/// What a restore outcome does to the journal row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum JournalDecision {
    Delete,
    MarkFailed(String),
    NoMutation,
}

/// Only a verified restore deletes the row (I2); a failure records its error.
pub(crate) fn decide(state: PrefixVersionRestoreState, error: Option<&str>) -> JournalDecision {
    match state {
        PrefixVersionRestoreState::Succeeded => JournalDecision::Delete,
        PrefixVersionRestoreState::Failed => {
            JournalDecision::MarkFailed(error.unwrap_or(MSG_RESTORE_FAILED).to_string())
        }
        PrefixVersionRestoreState::NotRequired | PrefixVersionRestoreState::Pending => {
            JournalDecision::NoMutation
        }
    }
}

/// Result of one recovery attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RecoveryResult {
    /// No row (or it vanished under the key).
    Clean,
    /// Verified restore; row deleted.
    Restored,
    /// Restore failed; row marked `failed` when possible.
    RestoreFailed { error: String },
    /// Verified restore, but the row could not be deleted; row `failed` when possible.
    CleanupFailed { error: String },
    /// Row failed validation; marked `failed`, never executed.
    Corrupt { error: String },
    /// `failed` row while failed rows are excluded (startup, pre-install).
    SkippedFailed,
    /// A live process uses the prefix; row left `pending`.
    SkippedInUse,
    /// Another job holds the prefix key.
    SkippedBusy,
    /// The job was cancelled (app shutdown) before the restore started, or
    /// the runtime shut down; the row was left as it was.
    SkippedCancelled,
    /// The journal store is unavailable.
    StoreUnavailable,
}

/// Install gate after pre-install recovery: only a clean or restored prefix
/// may be mutated.
///
/// # Errors
/// `Unavailable` when the journal store is unavailable; otherwise
/// `Conflict` [`MSG_REPAIR_REQUIRED`].
pub(crate) fn install_gate(result: &RecoveryResult) -> Result<(), AppError> {
    match result {
        RecoveryResult::Clean | RecoveryResult::Restored => Ok(()),
        RecoveryResult::StoreUnavailable => Err(AppError::new(
            AppErrorKind::Unavailable,
            "metadata database is unavailable",
        )),
        RecoveryResult::SkippedCancelled => Err(AppError::new(
            AppErrorKind::Cancelled,
            "the prefix job was cancelled",
        )),
        RecoveryResult::RestoreFailed { .. }
        | RecoveryResult::CleanupFailed { .. }
        | RecoveryResult::Corrupt { .. }
        | RecoveryResult::SkippedFailed
        | RecoveryResult::SkippedInUse
        | RecoveryResult::SkippedBusy => {
            Err(AppError::new(AppErrorKind::Conflict, MSG_REPAIR_REQUIRED))
        }
    }
}
