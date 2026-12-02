//! The rows of a [`super::KeyValueTable`] and their validation.

use std::collections::HashMap;

/// One row of a key/value table (an environment variable: name and value).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct KeyValueRow {
    pub key: String,
    pub value: String,
}

impl KeyValueRow {
    pub fn new(key: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            value: value.into(),
        }
    }

    /// Whether both cells are empty (a row just added and not filled in yet).
    fn is_draft(&self) -> bool {
        self.key.trim().is_empty() && self.value.trim().is_empty()
    }
}

/// Why a row is invalid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowError {
    /// The row has a value but no name.
    EmptyKey,
    /// Another row has the same name.
    DuplicateKey,
}

impl RowError {
    /// The message shown under the row. Fixed text: it never repeats what the user typed.
    pub fn message(&self) -> &'static str {
        match self {
            Self::EmptyKey => "Enter a name",
            Self::DuplicateKey => "Duplicate name",
        }
    }
}

/// Which cell of a row an input edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyValueCell {
    Key,
    Value,
}

/// A key or value input lost focus, after the edit it reported was applied. Classic saves
/// environment variables on blur, not on each keystroke.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyValueBlur {
    /// The row of the input that lost focus.
    pub index: usize,
    /// The input that lost focus.
    pub cell: KeyValueCell,
    /// The table's rows now, the edit applied.
    pub rows: Vec<KeyValueRow>,
}

/// The error of each row of `rows`, in order.
///
/// A fully empty row is a draft and has no error. A row with a value but a blank name is
/// [`RowError::EmptyKey`]. Every row whose trimmed name appears more than once is
/// [`RowError::DuplicateKey`], so all copies show it. Names compare case-sensitively, as Linux
/// environment variables do.
pub fn row_errors(rows: &[KeyValueRow]) -> Vec<Option<RowError>> {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for row in rows {
        let key = row.key.trim();
        if !key.is_empty() {
            *counts.entry(key).or_default() += 1;
        }
    }
    rows.iter()
        .map(|row| {
            let key = row.key.trim();
            if row.is_draft() {
                None
            } else if key.is_empty() {
                Some(RowError::EmptyKey)
            } else if counts.get(key).is_some_and(|&n| n > 1) {
                Some(RowError::DuplicateKey)
            } else {
                None
            }
        })
        .collect()
}
