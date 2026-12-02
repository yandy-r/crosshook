//! Launch options sub-tabs: the strip and the per-tab view state of Hero
//! Detail's Launch options tab (M3-01).
//!
//! Parity oracles: React `useTabVisibility.ts` and `LaunchSubTabs.tsx` (the
//! strip), `CustomEnvironmentVariablesSection.tsx` (the environment rows),
//! and `OfflineTabContent.tsx` with `OfflineStatusBadge.tsx` (offline
//! readiness). Classic keeps its TypeScript copies; the committed fixtures
//! under `tests/fixtures/ts_parity/` freeze the behaviour both must match.
//!
//! All state is runtime-only (nothing persists).

#[cfg(feature = "app")]
mod app;
pub mod environment;
pub mod offline;
pub mod subtabs;

pub use environment::{EnvRowId, EnvVarRecord, EnvVarRow, EnvironmentDraft};
pub use offline::{OfflineCheck, OfflineReport, OfflineSeverity, VerifiedTrainerHash};
pub use subtabs::{visible_launch_tabs, LaunchSubTab, LaunchSubTabIntent, LaunchSubTabState};
