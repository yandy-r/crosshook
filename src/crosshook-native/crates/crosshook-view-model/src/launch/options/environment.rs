//! The Environment sub-tab's draft: the profile's custom environment
//! variables as an editable table.
//!
//! Parity oracle: React `CustomEnvironmentVariablesSection.tsx` (rows, the
//! reserved keys, the per-row validation and the record conversions) and
//! `useLaunchEnvironmentAutosave.ts` (the order-independent signature the
//! autosave dedupes on). The draft is runtime-only; the saved record is the
//! profile's `launch.custom_env_vars`.

use std::collections::BTreeMap;

/// Identifies one row of the table across edits (the row's `crypto.randomUUID`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EnvRowId(pub u64);

/// One environment variable row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvVarRow {
    /// Stable row id.
    pub id: EnvRowId,
    /// Variable name.
    pub key: String,
    /// Variable value.
    pub value: String,
}

/// The editable rows of a profile's custom environment variables.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvironmentDraft {
    /// The rows, in table order.
    pub rows: Vec<EnvVarRow>,
    /// Id the next added row takes.
    pub next_id: u64,
}

impl EnvironmentDraft {
    /// An empty draft.
    #[must_use]
    pub fn empty() -> Self {
        Self {
            rows: Vec::new(),
            next_id: 0,
        }
    }
}

/// The profile record of a draft: `BTreeMap` as the profile stores it.
pub type EnvVarRecord = BTreeMap<String, String>;
