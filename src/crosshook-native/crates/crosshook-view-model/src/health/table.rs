//! Sort, status filter and name search for the health table, ported from
//! Classic `useHealthDashboardState.ts` and `health-dashboard/utils.ts`.

use std::borrow::Borrow;
use std::cmp::Ordering;
use std::collections::HashMap;

use super::model::{Report, Status};
use super::offline::{self, OfflineReport};

/// A sortable column of the health table.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum SortField {
    /// Status rank, ties by name.
    #[default]
    Status,
    /// Profile name.
    Name,
    /// Number of issues.
    Issues,
    /// Last successful launch.
    LastSuccess,
    /// Launch method.
    LaunchMethod,
    /// Failures in the last 30 days.
    Failures,
    /// Favorite flag.
    Favorite,
    /// Version correlation rank.
    VersionStatus,
    /// Offline readiness score (-1 without one), ties by name.
    OfflineScore,
}

impl SortField {
    /// Every sortable column, in table order.
    pub const ALL: [Self; 9] = [
        Self::Status,
        Self::Name,
        Self::Issues,
        Self::LastSuccess,
        Self::LaunchMethod,
        Self::Failures,
        Self::Favorite,
        Self::VersionStatus,
        Self::OfflineScore,
    ];
}

/// Sort direction.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum SortDirection {
    /// Smallest first.
    Ascending,
    /// Largest first (Classic's default, on status).
    #[default]
    Descending,
}

/// The table's sort: Classic starts on status, descending.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Sort {
    /// Sorted column.
    pub field: SortField,
    /// Direction.
    pub direction: SortDirection,
}

impl Sort {
    /// Classic `handleSort`: the active column flips, a new column starts ascending.
    pub fn toggled(self, field: SortField) -> Self {
        if field == self.field {
            let direction = match self.direction {
                SortDirection::Ascending => SortDirection::Descending,
                SortDirection::Descending => SortDirection::Ascending,
            };
            Self { field, direction }
        } else {
            Self {
                field,
                direction: SortDirection::Ascending,
            }
        }
    }
}

/// The status filter pills.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum StatusFilter {
    /// No filter.
    #[default]
    All,
    /// Only one status.
    Only(Status),
}

impl StatusFilter {
    /// The pills, in Classic order, with their labels.
    pub const PILLS: [(Self, &'static str); 4] = [
        (Self::All, "All"),
        (Self::Only(Status::Healthy), "Healthy"),
        (Self::Only(Status::Stale), "Stale"),
        (Self::Only(Status::Broken), "Broken"),
    ];

    fn matches(self, report: &Report) -> bool {
        match self {
            Self::All => true,
            Self::Only(status) => report.status == status,
        }
    }
}

/// Classic `VERSION_STATUS_RANK`; unknown values rank -1.
pub fn version_rank(status: Option<&str>) -> i8 {
    match status.unwrap_or("unknown") {
        "both_changed" => 3,
        "game_updated" | "trainer_changed" => 2,
        "matched" => 1,
        "update_in_progress" => 0,
        _ => -1,
    }
}

/// Classic `getVersionStatusLabel`.
pub fn version_label(status: Option<&str>) -> &'static str {
    match status {
        Some("matched") => "Matched",
        Some("game_updated") => "Game Updated",
        Some("trainer_changed") => "Trainer Changed",
        Some("both_changed") => "Both Changed",
        Some("update_in_progress") => "Updating",
        Some("unknown") => "Unknown",
        _ => "Untracked",
    }
}

/// An approximation of JavaScript `localeCompare` in the default ICU collation for
/// the names CrossHook stores: case-insensitive first, lowercase before uppercase on
/// a tie.
pub fn locale_cmp(a: &str, b: &str) -> Ordering {
    folded_cmp(&fold(a), a, &fold(b), b)
}

/// `value` lowercased, the primary key of [`locale_cmp`].
fn fold(value: &str) -> String {
    // The whole-string conversion, like the query's (a final sigma folds to ς).
    value.to_lowercase()
}

/// [`locale_cmp`] over already folded keys (sorting folds each name once, not per
/// comparison): folded order, then lowercase before uppercase at the first difference.
fn folded_cmp(folded_a: &str, a: &str, folded_b: &str, b: &str) -> Ordering {
    folded_a.cmp(folded_b).then_with(|| {
        a.chars()
            .zip(b.chars())
            .find(|(x, y)| x != y)
            .map_or(Ordering::Equal, |(x, y)| {
                y.is_lowercase().cmp(&x.is_lowercase())
            })
    })
}

/// The folded text keys of one report.
struct Keys {
    name: String,
    method: String,
    offline: i16,
}

impl Keys {
    fn of(report: &Report, offline: &HashMap<String, OfflineReport>) -> Self {
        Self {
            name: fold(&report.name),
            method: fold(&report.launch_method),
            offline: offline::sort_score(report, offline),
        }
    }
}

/// The last-success timestamp, `""` when unknown (Classic's `?? ''`).
fn last_success(report: &Report) -> &str {
    report
        .metadata
        .as_ref()
        .and_then(|m| m.last_success.as_deref())
        .unwrap_or("")
}

fn metadata_cmp<T: Ord>(a: &Report, b: &Report, key: impl Fn(&Report) -> T) -> Ordering {
    key(a).cmp(&key(b))
}

/// Classic's comparator: favorites first whatever the direction, then the column
/// (with its tie-breaks), flipped for descending. It sees no offline readiness, so
/// [`SortField::OfflineScore`] orders by name here; [`visible`] sorts with it.
pub fn compare(a: &Report, b: &Report, sort: Sort) -> Ordering {
    let none = HashMap::new();
    compare_keyed((a, &Keys::of(a, &none)), (b, &Keys::of(b, &none)), sort)
}

fn compare_keyed((a, ka): (&Report, &Keys), (b, kb): (&Report, &Keys), sort: Sort) -> Ordering {
    let favorite = b.is_favorite().cmp(&a.is_favorite());
    if favorite != Ordering::Equal {
        return favorite;
    }
    let by_name = || folded_cmp(&ka.name, &a.name, &kb.name, &b.name);
    let order = match sort.field {
        SortField::Name => by_name(),
        SortField::Status => a.status.rank().cmp(&b.status.rank()).then_with(by_name),
        SortField::Issues => a.issues.len().cmp(&b.issues.len()),
        SortField::LastSuccess => last_success(a).cmp(last_success(b)),
        SortField::LaunchMethod => {
            folded_cmp(&ka.method, &a.launch_method, &kb.method, &b.launch_method)
        }
        SortField::Failures => metadata_cmp(a, b, |r| {
            r.metadata.as_ref().map_or(0, |m| m.failure_count_30d)
        }),
        SortField::Favorite => Ordering::Equal,
        SortField::OfflineScore => ka.offline.cmp(&kb.offline).then_with(by_name),
        SortField::VersionStatus => metadata_cmp(a, b, |r| {
            version_rank(
                r.metadata
                    .as_ref()
                    .and_then(|m| m.version_status.as_deref()),
            )
        }),
    };
    match sort.direction {
        SortDirection::Ascending => order,
        SortDirection::Descending => order.reverse(),
    }
}

/// Whether `report` passes the status filter and the name search (case-insensitive
/// substring of the trimmed query, Classic `filteredProfiles`).
pub fn matches(report: &Report, filter: StatusFilter, query: &str) -> bool {
    if !filter.matches(report) {
        return false;
    }
    let query = query.trim().to_lowercase();
    query.is_empty() || report.name.to_lowercase().contains(&query)
}

/// Indices of `reports` that pass the filter and search, in sorted order. The sort is
/// stable over the input order, like `Array.prototype.sort`.
pub fn visible<R: Borrow<Report>>(
    reports: &[R],
    filter: StatusFilter,
    query: &str,
    sort: Sort,
    offline: &HashMap<String, OfflineReport>,
) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    let mut shown: Vec<(usize, Keys)> = reports
        .iter()
        .enumerate()
        .filter(|(_, report)| {
            let report = (*report).borrow();
            filter.matches(report) && (query.is_empty() || fold(&report.name).contains(&query))
        })
        .map(|(index, report)| (index, Keys::of(report.borrow(), offline)))
        .collect();
    shown.sort_by(|(a, ka), (b, kb)| {
        compare_keyed((reports[*a].borrow(), ka), (reports[*b].borrow(), kb), sort)
    });
    shown.into_iter().map(|(index, _)| index).collect()
}
