//! The Host Tools dashboard (M4-05, YAN-791): the cached readiness snapshot,
//! its capability tiles, the inventory filters and the per-tool details.
//!
//! Parity oracle: Classic `HostToolsPage.tsx`, `components/host-readiness/*`
//! and `hooks/useHostReadiness.ts`. The page paints the persisted snapshot
//! first; the live probe is the shell's nag board probe (one `host-readiness`
//! job for both), and the page re-reads the snapshot when that probe answers.
//! [`HostToolsModel`] holds the page state; the selectors in [`select`] are
//! the Classic filter, grouping and metric formulas.

#[cfg(feature = "app")]
mod app;
mod model;
pub mod select;
mod text;
mod types;

#[cfg(test)]
mod model_tests;
#[cfg(test)]
mod select_tests;

pub use model::{Effect, HostToolsModel, Intent};
pub use select::{
    capability_count_line, category_label, filter_tools, metrics, sorted_capabilities,
    AvailabilityTone, CardStatus, GroupTone, Metrics, ToolGroups,
};
pub use text::{relative_day_label, tool_tooltip, STALE_AFTER_HOURS};
pub use types::{
    AvailabilityFilter, CapabilityState, CapabilityTile, CategoryFilter, Filters,
    HostToolsSnapshot, InstallHint, ToolDetails,
};
