//! Trainer and game version tracking (M4-15): the correlation status and its
//! badge ([`model`]), the snapshot detail and the manual-version rule, and the
//! Trainer tab's version panel ([`panel`]): check, set a trainer version and
//! acknowledge a change.
//!
//! Parity oracle: Classic `useVersionCheck.ts`, `useSetTrainerVersion.ts`,
//! `TrainerVersionSetField.tsx`, `useAcknowledgeVersionChange.ts` and the
//! "Mark as verified" action of `HeroProfileActionsBar.tsx`. Runtime-only: the
//! snapshots live in the metadata store, read and written through the
//! `crosshook-app` version service.
//!
//! ```
//! use crosshook_view_model::version::{VersionBadge, VersionStatus};
//!
//! assert_eq!(VersionStatus::parse("game_updated"), Some(VersionStatus::GameUpdated));
//! assert_eq!(VersionStatus::GameUpdated.badge(), VersionBadge::Mismatch);
//! assert_eq!(VersionStatus::GameUpdated.label(), "Game Updated");
//! ```

#[cfg(feature = "app")]
mod app;
pub mod model;
pub mod panel;

pub use model::{
    or_dash, validate_trainer_version, VersionBadge, VersionCheck, VersionSnapshot, VersionStatus,
    MAX_TRAINER_VERSION_CHARS,
};
pub use panel::{
    VersionEffect, VersionIntent, VersionPanel, ACKNOWLEDGE_FAILED, CHECK_FAILED,
    METADATA_UNAVAILABLE, SET_FAILED,
};
