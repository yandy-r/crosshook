//! The Environment sub-tab's draft: the profile's custom environment
//! variables as an editable table.
//!
//! Parity oracle: React `CustomEnvironmentVariablesSection.tsx` (rows, the
//! reserved keys, the per-row validation and the record conversions) and
//! `useLaunchEnvironmentAutosave.ts` (the order-independent signature the
//! autosave dedupes on). The draft is runtime-only; the saved record is the
//! profile's `launch.custom_env_vars`.
//!
//! Per-row validation ([`validation`]) keeps Classic's texts and precedence.
//! The reserved-key mirror is checked against core's `is_reserved_env_key`
//! under the `app` feature.

use std::collections::BTreeMap;

use crate::ViewModel;
use validation::{duplicate_row_ids, row_error};

mod validation;

#[cfg(all(test, feature = "app"))]
mod app_tests;
#[cfg(test)]
mod tests;

pub use validation::{
    classic_trim, is_reserved_env_key, EnvRowError, BLOCKED_ENV_KEY_PREFIXES, RESERVED_ENV_KEYS,
};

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

/// The profile record of a draft: `BTreeMap` as the profile stores it.
pub type EnvVarRecord = BTreeMap<String, String>;

/// Inputs of [`EnvironmentDraft`]: the component's edits (`applyRows`) and
/// its sync effect (`Reseed`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnvDraftIntent {
    /// Type into the key field of the row `id`.
    SetKey {
        /// The row.
        id: EnvRowId,
        /// The new key text.
        key: String,
    },
    /// Type into the value field of the row `id`.
    SetValue {
        /// The row.
        id: EnvRowId,
        /// The new value text.
        value: String,
    },
    /// Remove the row.
    RemoveRow(EnvRowId),
    /// Append a blank row.
    AddRow,
    /// The profile's saved record changed elsewhere: reseed unless the
    /// draft already shows it ([`EnvironmentDraft::reseed`]).
    Reseed(EnvVarRecord),
}

/// What the draft asks its host to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnvDraftEffect {
    /// Write `record` to the profile's `launch.custom_env_vars` (Classic
    /// `onUpdateProfile`). Emitted after every edit that leaves the table
    /// valid; an invalid table emits nothing, so the profile keeps its last
    /// valid record while the user fixes the row.
    UpdateRecord(EnvVarRecord),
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

    /// A draft showing `record`: one row per entry in record order (Classic
    /// `recordToCustomEnvRows`), with ids `0..n` and `next_id == n`.
    #[must_use]
    pub fn from_env_vars(record: &EnvVarRecord) -> Self {
        let (rows, next_id) = rows_from(record, 0);
        Self { rows, next_id }
    }

    /// The record the table stands for (Classic `customEnvRowsToRecord`):
    /// rows with a blank key are skipped, untrimmed keys are kept as typed,
    /// and a later duplicate key overwrites an earlier one.
    #[must_use]
    pub fn to_env_vars(&self) -> EnvVarRecord {
        self.rows
            .iter()
            .filter(|row| !classic_trim(&row.key).is_empty())
            .map(|row| (row.key.clone(), row.value.clone()))
            .collect()
    }

    /// Deterministic, order-independent signature of `record`
    /// (`envVarSignature`): two records with the same pairs sign the same.
    /// Compared only within this crate.
    #[must_use]
    pub fn signature(record: &EnvVarRecord) -> String {
        format!("{record:?}")
    }

    /// Each row's error, in table order ([`Self::row_error`]).
    #[must_use]
    pub fn row_errors(&self) -> Vec<Option<EnvRowError>> {
        let duplicates = duplicate_row_ids(&self.rows);
        self.rows
            .iter()
            .map(|row| row_error(row, &duplicates))
            .collect()
    }

    /// Why the row `id` is invalid, in Classic's order: a duplicate trimmed
    /// key first, then the key field (`=`, NUL, reserved), then a NUL in the
    /// value, then a value without a name. `None` for a valid row or an
    /// unknown id.
    #[must_use]
    pub fn row_error(&self, id: EnvRowId) -> Option<EnvRowError> {
        let row = self.rows.iter().find(|row| row.id == id)?;
        let duplicates = duplicate_row_ids(&self.rows);
        row_error(row, &duplicates)
    }

    /// Whether any row is invalid (Classic `customEnvRowsHaveErrors`).
    #[must_use]
    pub fn has_errors(&self) -> bool {
        let duplicates = duplicate_row_ids(&self.rows);
        self.rows
            .iter()
            .any(|row| row_error(row, &duplicates).is_some())
    }

    /// The record to write to the profile: `Some` only while every row is
    /// valid. Classic skips the profile update while any row is invalid.
    #[must_use]
    pub fn pending_record(&self) -> Option<EnvVarRecord> {
        (!self.has_errors()).then(|| self.to_env_vars())
    }

    /// Replace the key of the row `id` (no-op for an unknown id).
    pub fn set_key(&mut self, id: EnvRowId, key: impl Into<String>) {
        if let Some(row) = self.rows.iter_mut().find(|row| row.id == id) {
            row.key = key.into();
        }
    }

    /// Replace the value of the row `id` (no-op for an unknown id).
    pub fn set_value(&mut self, id: EnvRowId, value: impl Into<String>) {
        if let Some(row) = self.rows.iter_mut().find(|row| row.id == id) {
            row.value = value.into();
        }
    }

    /// Remove the row `id` (no-op for an unknown id).
    pub fn remove_row(&mut self, id: EnvRowId) {
        self.rows.retain(|row| row.id != id);
    }

    /// Append a blank row and return its id.
    pub fn add_row(&mut self) -> EnvRowId {
        let id = EnvRowId(self.next_id);
        self.next_id += 1;
        self.rows.push(EnvVarRow {
            id,
            key: String::new(),
            value: String::new(),
        });
        id
    }

    /// Classic's sync effect: show `record` unless the draft already stands
    /// for it. An unchanged record keeps every row (and its id), including
    /// blank rows the user is still filling in; a changed one replaces the
    /// rows with fresh ids that no earlier row of this draft had.
    pub fn reseed(&mut self, record: &EnvVarRecord) {
        if Self::signature(&self.to_env_vars()) == Self::signature(record) {
            return;
        }
        let (rows, next_id) = rows_from(record, self.next_id);
        self.rows = rows;
        self.next_id = next_id;
    }
}

/// Rows for `record`, numbered from `first_id`; also returns the id after
/// the last one.
fn rows_from(record: &EnvVarRecord, first_id: u64) -> (Vec<EnvVarRow>, u64) {
    let mut next_id = first_id;
    let rows = record
        .iter()
        .map(|(key, value)| {
            let id = EnvRowId(next_id);
            next_id += 1;
            EnvVarRow {
                id,
                key: key.clone(),
                value: value.clone(),
            }
        })
        .collect();
    (rows, next_id)
}

impl ViewModel for EnvironmentDraft {
    type Intent = EnvDraftIntent;
    type Effect = EnvDraftEffect;

    /// Applies an edit and returns the record to write when the table is
    /// valid (Classic `applyRows`). `Reseed` never writes: the profile
    /// already holds that record.
    fn reduce(&mut self, intent: EnvDraftIntent) -> Vec<EnvDraftEffect> {
        match intent {
            EnvDraftIntent::SetKey { id, key } => self.set_key(id, key),
            EnvDraftIntent::SetValue { id, value } => self.set_value(id, value),
            EnvDraftIntent::RemoveRow(id) => self.remove_row(id),
            EnvDraftIntent::AddRow => {
                self.add_row();
            }
            EnvDraftIntent::Reseed(record) => {
                self.reseed(&record);
                return Vec::new();
            }
        }
        self.pending_record()
            .map(EnvDraftEffect::UpdateRecord)
            .into_iter()
            .collect()
    }
}
