//! The dashboard's supporting rollups, ported from Classic's `health-dashboard/`
//! panels and `useProfileHealth.ts` trends: issue categories, recent failures,
//! launcher drift, community imports that need follow-up, and status trends against
//! the cached snapshots.

use std::collections::HashMap;
use std::sync::Arc;

use super::model::{CachedSnapshot, Issue, Report, Severity, Status, Summary};

/// One issue category and how many issues fall in it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Category {
    /// Classic's label ("Missing executable", …).
    pub label: &'static str,
    /// Issues in the category.
    pub count: usize,
}

/// Classic `categorizeIssue`: the first matching rule names the category.
pub fn categorize(issue: &Issue) -> &'static str {
    match issue.field.as_str() {
        "game.executable_path" => "Missing executable",
        "trainer.path" => "Missing trainer",
        field if field.starts_with("injection.dll_paths") => "Missing DLL",
        "steam.proton_path" | "runtime.proton_path" => "Missing/invalid Proton path",
        "steam.compatdata_path" => "Inaccessible compatdata",
        "runtime.prefix_path" => "Missing prefix path",
        _ if issue.severity == Severity::Warning => "Inaccessible path",
        _ => "Other",
    }
}

/// The issue breakdown: non-informational issues per category, largest first (ties in
/// first-seen order), and the count of every issue (informational ones included).
pub fn issue_breakdown(rows: &[Arc<Report>]) -> (Vec<Category>, usize) {
    let mut categories: Vec<Category> = Vec::new();
    let mut total = 0;
    for issue in rows.iter().flat_map(|report| report.issues.iter()) {
        total += 1;
        if issue.severity == Severity::Info {
            continue;
        }
        let label = categorize(issue);
        match categories.iter_mut().find(|c| c.label == label) {
            Some(category) => category.count += 1,
            None => categories.push(Category { label, count: 1 }),
        }
    }
    categories.sort_by_key(|c| std::cmp::Reverse(c.count));
    (categories, total)
}

/// A profile with failed launches in the last 30 days.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecentFailure {
    /// Profile name.
    pub name: String,
    /// Failures in the last 30 days.
    pub failures: i64,
    /// Last successful launch, if any.
    pub last_success: Option<String>,
}

/// Classic `RecentFailuresPanel`: every profile of the batch (the unknown-profile
/// sentinel included) with a failure, most failures first.
pub fn recent_failures(summary: &Summary) -> Vec<RecentFailure> {
    let mut rows: Vec<RecentFailure> = summary
        .profiles
        .iter()
        .filter_map(|report| {
            let meta = report.metadata.as_ref()?;
            (meta.failure_count_30d > 0).then(|| RecentFailure {
                name: report.name.clone(),
                failures: meta.failure_count_30d,
                last_success: meta.last_success.clone(),
            })
        })
        .collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.failures));
    rows
}

/// Classic `DRIFT_STATE_MESSAGES`, falling back to the raw state.
pub fn drift_message(state: &str) -> String {
    match state {
        "missing" => "Exported launcher not found".to_owned(),
        "moved" => "Launcher has moved".to_owned(),
        "stale" => "Launcher may be outdated".to_owned(),
        other => other.to_owned(),
    }
}

/// Classic `LauncherDriftPanel`: profiles whose exported launcher drifted, in table
/// input order, as `(name, message)`.
pub fn launcher_drift(rows: &[Arc<Report>]) -> Vec<(String, String)> {
    rows.iter()
        .filter_map(|report| {
            let state = report.metadata.as_ref()?.launcher_drift_state.as_deref()?;
            (state != "aligned" && state != "unknown")
                .then(|| (report.name.clone(), drift_message(state)))
        })
        .collect()
}

/// Classic `CommunityImportHealthPanel`: community imports that are not healthy.
pub fn community_follow_up(rows: &[Arc<Report>]) -> Vec<Arc<Report>> {
    rows.iter()
        .filter(|report| {
            report.status != Status::Healthy
                && report
                    .metadata
                    .as_ref()
                    .is_some_and(|m| m.is_community_import)
        })
        .cloned()
        .collect()
}

/// Which way a count or a status moved since the cached snapshot.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Trend {
    /// Up (a card count) or worse (a row).
    Up,
    /// Down (a card count) or better (a row).
    Down,
}

/// Classic `cardTrends`: `summary`'s count of `status` against the cached snapshots'.
/// `None` without snapshots or when unchanged.
pub fn card_trend(summary: &Summary, cached: &[CachedSnapshot], status: Status) -> Option<Trend> {
    if cached.is_empty() {
        return None;
    }
    let now = match status {
        Status::Healthy => summary.healthy,
        Status::Stale => summary.stale,
        Status::Broken => summary.broken,
    };
    let before = cached.iter().filter(|row| row.status == status).count();
    match now.cmp(&before) {
        std::cmp::Ordering::Greater => Some(Trend::Up),
        std::cmp::Ordering::Less => Some(Trend::Down),
        std::cmp::Ordering::Equal => None,
    }
}

/// Classic `trendByName`: each profile whose status rank moved since its cached
/// snapshot, `Up` meaning worse.
pub fn row_trends(rows: &[Arc<Report>], cached: &[CachedSnapshot]) -> HashMap<String, Trend> {
    let before: HashMap<&str, Status> = cached
        .iter()
        .map(|row| (row.profile_name.as_str(), row.status))
        .collect();
    rows.iter()
        .filter_map(|report| {
            let old = before.get(report.name.as_str())?;
            match report.status.rank().cmp(&old.rank()) {
                std::cmp::Ordering::Greater => Some((report.name.clone(), Trend::Up)),
                std::cmp::Ordering::Less => Some((report.name.clone(), Trend::Down)),
                std::cmp::Ordering::Equal => None,
            }
        })
        .collect()
}

/// Profiles with a stale Proton path (Classic's `missingProtonCount`).
pub fn missing_proton_count(rows: &[Arc<Report>]) -> usize {
    rows.iter()
        .filter(|report| {
            report
                .issues
                .iter()
                .any(|issue| categorize(issue) == "Missing/invalid Proton path")
        })
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::health::model::Metadata;

    fn issue(field: &str, severity: Severity) -> Issue {
        Issue {
            field: field.to_owned(),
            severity,
            ..Issue::default()
        }
    }

    fn report(name: &str, status: Status, issues: Vec<Issue>, meta: Metadata) -> Arc<Report> {
        Arc::new(Report {
            name: name.to_owned(),
            status,
            issues,
            metadata: Some(meta),
            ..Report::default()
        })
    }

    #[test]
    fn issues_fall_in_classic_categories() {
        assert_eq!(
            categorize(&issue("injection.dll_paths[2]", Severity::Error)),
            "Missing DLL"
        );
        assert_eq!(
            categorize(&issue("runtime.proton_path", Severity::Warning)),
            "Missing/invalid Proton path"
        );
        assert_eq!(
            categorize(&issue("custom", Severity::Warning)),
            "Inaccessible path"
        );
        assert_eq!(categorize(&issue("custom", Severity::Error)), "Other");
    }

    #[test]
    fn breakdown_counts_actionable_issues_largest_first() {
        let rows = vec![
            report(
                "a",
                Status::Broken,
                vec![
                    issue("trainer.path", Severity::Error),
                    issue("game.executable_path", Severity::Error),
                    issue("offline_readiness.x", Severity::Info),
                ],
                Metadata::default(),
            ),
            report(
                "b",
                Status::Broken,
                vec![issue("game.executable_path", Severity::Error)],
                Metadata::default(),
            ),
        ];
        let (categories, total) = issue_breakdown(&rows);
        assert_eq!(total, 4);
        assert_eq!(
            categories,
            [
                Category {
                    label: "Missing executable",
                    count: 2
                },
                Category {
                    label: "Missing trainer",
                    count: 1
                },
            ]
        );
        assert_eq!(missing_proton_count(&rows), 0);
    }

    #[test]
    fn failures_drift_and_community_follow_classic_filters() {
        let failing = |n: i64| Metadata {
            failure_count_30d: n,
            ..Metadata::default()
        };
        let summary = Summary {
            profiles: Arc::new(vec![
                report("one", Status::Healthy, vec![], failing(1)),
                report("<unknown>", Status::Broken, vec![], failing(3)),
                report("none", Status::Healthy, vec![], failing(0)),
            ]),
            ..Summary::default()
        };
        let names: Vec<_> = recent_failures(&summary)
            .into_iter()
            .map(|r| r.name)
            .collect();
        assert_eq!(names, ["<unknown>", "one"]);

        let drift = |state: &str| Metadata {
            launcher_drift_state: Some(state.to_owned()),
            ..Metadata::default()
        };
        let rows = vec![
            report("a", Status::Healthy, vec![], drift("aligned")),
            report("b", Status::Healthy, vec![], drift("missing")),
            report("c", Status::Healthy, vec![], drift("unknown")),
            report("d", Status::Healthy, vec![], drift("weird")),
        ];
        assert_eq!(
            launcher_drift(&rows),
            [
                ("b".to_owned(), "Exported launcher not found".to_owned()),
                ("d".to_owned(), "weird".to_owned()),
            ]
        );

        let community = Metadata {
            is_community_import: true,
            ..Metadata::default()
        };
        let rows = vec![
            report("ok", Status::Healthy, vec![], community.clone()),
            report("bad", Status::Stale, vec![], community),
            report("mine", Status::Broken, vec![], Metadata::default()),
        ];
        let names: Vec<_> = community_follow_up(&rows)
            .iter()
            .map(|r| r.name.clone())
            .collect();
        assert_eq!(names, ["bad"]);
    }

    #[test]
    fn trends_compare_against_the_cached_snapshots() {
        let snap = |name: &str, status| CachedSnapshot {
            profile_name: name.to_owned(),
            status,
            ..CachedSnapshot::default()
        };
        let cached = vec![snap("a", Status::Healthy), snap("b", Status::Broken)];
        let summary = Summary {
            healthy: 0,
            broken: 2,
            ..Summary::default()
        };
        assert_eq!(
            card_trend(&summary, &cached, Status::Healthy),
            Some(Trend::Down)
        );
        assert_eq!(
            card_trend(&summary, &cached, Status::Broken),
            Some(Trend::Up)
        );
        assert_eq!(card_trend(&summary, &cached, Status::Stale), None);
        assert_eq!(card_trend(&summary, &[], Status::Broken), None);

        let rows = vec![
            report("a", Status::Broken, vec![], Metadata::default()),
            report("b", Status::Healthy, vec![], Metadata::default()),
            report("c", Status::Stale, vec![], Metadata::default()),
        ];
        let trends = row_trends(&rows, &cached);
        assert_eq!(trends.get("a"), Some(&Trend::Up));
        assert_eq!(trends.get("b"), Some(&Trend::Down));
        assert_eq!(trends.get("c"), None);
    }
}
