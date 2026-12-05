//! Glue between [`EnvironmentDraft`](crosshook_view_model::launch::options::EnvironmentDraft)
//! and the key/value table widget, shared by every custom environment
//! variables table (Launch › Environment, the Install form): the rows the
//! table draws, Classic's per-row error placement, and the positional rows
//! the table reports as edits of the draft's id-keyed rows.

use crosshook_view_model::launch::options::{EnvDraftIntent, EnvRowError, EnvVarRow};
use crosshook_widgets::form::{CellErrors, KeyValueRow};

/// The edits that turn `before` into `after`, row for row: the widget reports
/// positional rows, the draft keeps stable row ids.
pub(crate) fn diff_intents(before: &[EnvVarRow], after: &[KeyValueRow]) -> Vec<EnvDraftIntent> {
    let cell_edits = |row: &EnvVarRow, cells: &KeyValueRow| {
        let mut intents = Vec::new();
        if row.key != cells.key {
            intents.push(EnvDraftIntent::SetKey {
                id: row.id,
                key: cells.key.clone(),
            });
        }
        if row.value != cells.value {
            intents.push(EnvDraftIntent::SetValue {
                id: row.id,
                value: cells.value.clone(),
            });
        }
        intents
    };
    if after.len() == before.len() {
        return before
            .iter()
            .zip(after)
            .flat_map(|(row, cells)| cell_edits(row, cells))
            .collect();
    }
    if after.len() == before.len() + 1 {
        // The widget appends the new row.
        let mut intents: Vec<EnvDraftIntent> = before
            .iter()
            .zip(after)
            .flat_map(|(row, cells)| cell_edits(row, cells))
            .collect();
        intents.push(EnvDraftIntent::AddRow);
        return intents;
    }
    if after.len() + 1 == before.len() {
        // The removed row is the first one whose cells no longer line up; the
        // rows after it compare with their predecessor.
        let removed = before
            .iter()
            .zip(after)
            .position(|(row, cells)| row.key != cells.key || row.value != cells.value)
            .unwrap_or(after.len());
        let edits = after.iter().enumerate().filter_map(|(index, cells)| {
            let source = if index < removed { index } else { index + 1 };
            before.get(source).map(|row| cell_edits(row, cells))
        });
        return edits
            .flatten()
            .chain(std::iter::once(EnvDraftIntent::RemoveRow(
                before[removed].id,
            )))
            .collect();
    }
    Vec::new()
}

/// The rows of `draft` as the table draws them.
pub(crate) fn table_rows(rows: &[EnvVarRow]) -> Vec<KeyValueRow> {
    rows.iter()
        .map(|row| KeyValueRow::new(row.key.clone(), row.value.clone()))
        .collect()
}

/// Classic's `aria-invalid` and its one alert per row: a row's error marks
/// the value input when the value holds a NUL, else the key input (Classic
/// decides by the value, whichever error's message is shown).
pub(crate) fn cell_errors(rows: &[EnvVarRow], errors: &[Option<EnvRowError>]) -> Vec<CellErrors> {
    rows.iter()
        .zip(errors)
        .map(|(row, error)| {
            let Some(error) = error else {
                return CellErrors::default();
            };
            let message = Some(error.message().to_owned().into());
            if row.value.contains('\0') {
                CellErrors {
                    key: None,
                    value: message,
                }
            } else {
                CellErrors {
                    key: message,
                    value: None,
                }
            }
        })
        .collect()
}
