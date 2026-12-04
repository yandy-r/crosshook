//! Launch options sub-tabs: the strip and the per-tab view state of Hero
//! Detail's Launch options tab (M3-01).
//!
//! Parity oracles: React `useTabVisibility.ts` and `LaunchSubTabs.tsx` (the
//! strip), `CustomEnvironmentVariablesSection.tsx` (the environment rows),
//! `OfflineTabContent.tsx` with `OfflineStatusBadge.tsx` (offline
//! readiness), `LaunchOptimizationsPanel.tsx` (the optimization catalog
//! and presets, M3-02), `MangoHudConfigPanel.tsx` (the MangoHud panel,
//! M3-02) and `GamescopeConfigPanel.tsx` (the gamescope panel, M3-02). Classic keeps its TypeScript copies; the committed fixtures
//! under `tests/fixtures/ts_parity/` freeze the behaviour both must match
//! (`parity_tests.rs` replays `launch_subtabs.json`).
//!
//! All state is runtime-only (nothing persists).

#[cfg(feature = "app")]
mod app;
pub mod capability;
pub mod chip;
pub mod command_args;
pub mod conflicts;
pub mod environment;
pub mod gamescope;
pub mod mangohud;
pub mod offline;
pub mod optimistic;
pub mod optimizations;
pub mod protondb;
pub mod steam_options;
pub mod subtabs;
pub mod typed_text;

pub use capability::{CapabilityGate, CapabilityStatus};
pub use chip::{launch_autosave_status, merge_launch_statuses, AutosaveSectionLabel};
#[cfg(test)]
mod parity_tests;

pub use command_args::{
    ArgCategory, ArgRow, ArgSection, CommandArgCatalog, CommandArgEntry, CommandArgs,
    CustomTokenRow, CustomTokensDraft, ToggleBlocked,
};
pub use environment::{
    classic_trim, is_reserved_env_key, EnvDraftEffect, EnvDraftIntent, EnvRowError, EnvRowId,
    EnvVarRecord, EnvVarRow, EnvironmentDraft,
};
pub use gamescope::{
    GamescopeEdit, GamescopeFilter, GamescopeFlag, GamescopeNumber, GamescopeRecord, GamescopeText,
    ResolutionPreset, ResolutionTarget,
};
pub use mangohud::{MangoHudPosition, MangoHudPreset, MangoHudRecord, MangoHudStat, MangoHudStats};
pub use offline::{
    readiness_state_text, OfflineBadge, OfflineBadgeKind, OfflineCheck, OfflineEffect,
    OfflineIntent, OfflineReport, OfflineSeverity, OfflineTabState, VerifiedTrainerHash,
    HASH_UPDATE_FAILED_HELP, MIN_OFFLINE_READINESS_SCORE, TRAINER_HASH_COMMUNITY_MISMATCH,
    TRAINER_HASH_MISMATCH, TRAINER_HASH_VERIFY_FAILED, UNCACHED_NOTE,
};
pub use optimistic::{Optimistic, RolledBack};
pub use optimizations::presets::{BundledPreset, PresetChoice, PresetMenu};
pub use optimizations::{
    OptimizationCatalog, OptimizationCategory, OptimizationCounts, OptimizationEntry,
    OptimizationRow, OptimizationSection, OptimizationsRecord,
};
pub use steam_options::{
    CopyLabel, SteamAdvisoryInputs, SteamOptionsEffect, SteamOptionsIntent, SteamOptionsState,
    SteamPreview,
};
pub use subtabs::{visible_launch_tabs, LaunchSubTab, LaunchSubTabIntent, LaunchSubTabState};
pub use typed_text::TypedTexts;
