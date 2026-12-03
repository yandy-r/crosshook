//! The issue table's columns: Classic's live and cached health tables.

use std::sync::Arc;

use crosshook_view_model::health::table::version_label;
use crosshook_view_model::health::{CachedSnapshot, Report, SortField, Status};
use crosshook_widgets::r#virtual::{Column, ColumnWidth};
use crosshook_widgets::text::sanitize;
use gpui::{px, SharedString};

use crate::format::format_relative_time;

/// The fixed columns total 722 logical pixels; below this width the table scrolls
/// sideways so the Name column keeps about 180 pixels.
pub const MIN_TABLE_WIDTH: f32 = 920.0;
/// Longest profile name drawn in a cell.
const NAME_CHARS: usize = 80;

/// The badge text of a status ("✕ Broken").
pub fn status_text(status: Status) -> SharedString {
    format!("{} {}", status.glyph(), status.label()).into()
}

fn name(value: &str) -> SharedString {
    sanitize(value, NAME_CHARS, "Unnamed profile").into()
}

fn last_success(report: &Report) -> SharedString {
    match report
        .metadata
        .as_ref()
        .and_then(|m| m.last_success.as_deref())
    {
        Some(value) => format_relative_time(value, chrono::Local::now().fixed_offset()).into(),
        None => "N/A".into(),
    }
}

/// The column of each sortable field, in Classic header order.
pub fn column_of(field: SortField) -> usize {
    match field {
        SortField::Status => 0,
        SortField::Name => 1,
        SortField::Issues => 2,
        SortField::LastSuccess => 3,
        SortField::LaunchMethod => 4,
        SortField::Failures => 5,
        SortField::Favorite => 6,
        SortField::VersionStatus => 7,
    }
}

/// Classic's live table: every column but Source sorts (through the view-model).
pub fn live_columns() -> Vec<Column<Arc<Report>>> {
    let fixed = |w: f32| ColumnWidth::Fixed(px(w));
    vec![
        Column::new("Status", |r: &Arc<Report>| status_text(r.status))
            .width(fixed(110.))
            .sortable_externally(),
        Column::new("Name", |r: &Arc<Report>| name(&r.name)).sortable_externally(),
        Column::new("Issues", |r: &Arc<Report>| {
            r.issues.len().to_string().into()
        })
        .width(fixed(64.))
        .sortable_externally(),
        Column::new("Last Success", |r: &Arc<Report>| last_success(r))
            .width(fixed(110.))
            .sortable_externally(),
        Column::new("Method", |r: &Arc<Report>| {
            sanitize(&r.launch_method, 40, "").into()
        })
        .width(fixed(110.))
        .sortable_externally(),
        Column::new("Failures", |r: &Arc<Report>| match &r.metadata {
            Some(m) => m.failure_count_30d.to_string().into(),
            None => "N/A".into(),
        })
        .width(fixed(72.))
        .sortable_externally(),
        Column::new("★", |r: &Arc<Report>| {
            if r.is_favorite() { "★" } else { "" }.into()
        })
        .width(fixed(40.))
        .sortable_externally(),
        Column::new("Version", |r: &Arc<Report>| {
            version_label(
                r.metadata
                    .as_ref()
                    .and_then(|m| m.version_status.as_deref()),
            )
            .into()
        })
        .width(fixed(120.))
        .sortable_externally(),
        Column::new("Source", |r: &Arc<Report>| {
            if r.metadata.as_ref().is_some_and(|m| m.is_community_import) {
                "Community"
            } else {
                ""
            }
            .into()
        })
        .width(fixed(96.)),
    ]
}

/// Classic's cached table: shown before the first live batch, not sortable.
pub fn cached_columns() -> Vec<Column<CachedSnapshot>> {
    let fixed = |w: f32| ColumnWidth::Fixed(px(w));
    vec![
        Column::new("Status", |r: &CachedSnapshot| status_text(r.status)).width(fixed(110.)),
        Column::new("Name", |r: &CachedSnapshot| name(&r.profile_name)),
        Column::new("Issues", |r: &CachedSnapshot| {
            r.issue_count.to_string().into()
        })
        .width(fixed(64.)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sort_field_has_its_own_sortable_column() {
        let columns = live_columns();
        let mut seen = std::collections::BTreeSet::new();
        for field in SortField::ALL {
            let column = column_of(field);
            assert!(columns[column].is_sortable(), "{field:?}");
            assert!(seen.insert(column), "{field:?} shares a column");
        }
        assert!(!columns[8].is_sortable(), "Source does not sort");
    }
}
