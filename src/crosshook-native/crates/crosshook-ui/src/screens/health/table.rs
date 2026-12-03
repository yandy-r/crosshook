//! The issue table's columns: Classic's live and cached health tables.

use std::sync::Arc;

use std::collections::HashMap;

use chrono::{DateTime, FixedOffset};
use crosshook_view_model::health::signals::{row_trends, Trend};
use crosshook_view_model::health::table::version_label;
use crosshook_view_model::health::{CachedSnapshot, HealthDashboard, Report, SortField, Status};
use crosshook_widgets::r#virtual::{Column, ColumnWidth};
use crosshook_widgets::text::sanitize;
use gpui::{px, SharedString};

use crate::format::format_relative_time;

/// The fixed columns total 822 logical pixels (Status fits a trend and a cache age);
/// below this width the table scrolls sideways so Name keeps about 180 pixels.
pub const MIN_TABLE_WIDTH: f32 = 1020.0;
/// Longest profile name drawn in a cell.
const NAME_CHARS: usize = 80;

/// Classic `STALE_THRESHOLD_DAYS`: older cached snapshots are flagged in the Status cell.
const STALE_THRESHOLD_DAYS: i64 = 7;

/// One displayed row: the report plus what the Status cell adds from the snapshots.
#[derive(Clone, Debug)]
pub struct HealthRow {
    /// The profile's report.
    pub report: Arc<Report>,
    /// Status moved since the cached snapshot (`Up` is worse).
    pub trend: Option<Trend>,
    /// Age in days of a stale cached snapshot (Classic shows "(cached Nd ago)").
    pub cached_days: Option<i64>,
}

/// Classic `staleInfoByName`: days since the snapshot, when over the threshold (an
/// unreadable date counts as stale, at 8 days).
pub(super) fn stale_days(checked_at: &str, now: DateTime<FixedOffset>) -> Option<i64> {
    let Ok(then) = DateTime::parse_from_rfc3339(checked_at) else {
        return Some(STALE_THRESHOLD_DAYS + 1);
    };
    // Classic compares the fractional age, then shows the whole days.
    let age = now.signed_duration_since(then);
    (age > chrono::Duration::days(STALE_THRESHOLD_DAYS)).then_some(age.num_days())
}

/// The displayed rows, in display order.
pub fn rows(vm: &HealthDashboard, now: DateTime<FixedOffset>) -> Vec<HealthRow> {
    let all = vm.rows();
    let cached = vm.cached();
    let trends = if vm.summary().is_some() {
        row_trends(all, cached)
    } else {
        HashMap::new()
    };
    let ages: HashMap<&str, i64> = cached
        .iter()
        .filter_map(|row| Some((row.profile_name.as_str(), stale_days(&row.checked_at, now)?)))
        .collect();
    vm.visible()
        .iter()
        .filter_map(|&index| all.get(index))
        .map(|report| HealthRow {
            trend: trends.get(&report.name).copied(),
            cached_days: ages.get(report.name.as_str()).copied(),
            report: report.clone(),
        })
        .collect()
}

pub(super) fn status_cell(row: &HealthRow) -> SharedString {
    let mut text = format!(
        "{} {}",
        row.report.status.glyph(),
        row.report.status.label()
    );
    match row.trend {
        Some(Trend::Up) => text.push_str(" ↓"),
        Some(Trend::Down) => text.push_str(" ↑"),
        None => {}
    }
    if let Some(days) = row.cached_days {
        text.push_str(&format!(" (cached {days}d ago)"));
    }
    text.into()
}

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
pub fn live_columns() -> Vec<Column<HealthRow>> {
    let fixed = |w: f32| ColumnWidth::Fixed(px(w));
    vec![
        Column::new("Status", status_cell)
            .width(fixed(210.))
            .sortable_externally(),
        Column::new("Name", |row: &HealthRow| name(&row.report.name)).sortable_externally(),
        Column::new("Issues", |row: &HealthRow| {
            row.report.issues.len().to_string().into()
        })
        .width(fixed(64.))
        .sortable_externally(),
        Column::new("Last Success", |r: &HealthRow| last_success(&r.report))
            .width(fixed(110.))
            .sortable_externally(),
        Column::new("Method", |row: &HealthRow| {
            sanitize(&row.report.launch_method, 40, "").into()
        })
        .width(fixed(110.))
        .sortable_externally(),
        Column::new("Failures", |row: &HealthRow| match &row.report.metadata {
            Some(m) => m.failure_count_30d.to_string().into(),
            None => "N/A".into(),
        })
        .width(fixed(72.))
        .sortable_externally(),
        Column::new("★", |row: &HealthRow| {
            if row.report.is_favorite() { "★" } else { "" }.into()
        })
        .width(fixed(40.))
        .sortable_externally(),
        Column::new("Version", |row: &HealthRow| {
            version_label(
                row.report
                    .metadata
                    .as_ref()
                    .and_then(|m| m.version_status.as_deref()),
            )
            .into()
        })
        .width(fixed(120.))
        .sortable_externally(),
        Column::new("Source", |row: &HealthRow| {
            if row
                .report
                .metadata
                .as_ref()
                .is_some_and(|m| m.is_community_import)
            {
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
