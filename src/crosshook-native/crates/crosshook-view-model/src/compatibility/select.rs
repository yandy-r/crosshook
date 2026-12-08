//! Pure helpers behind the Trainer reports tab: the filter, the filter suggestions and the
//! card texts, with Classic's `CompatibilityViewer` rules.

use std::collections::BTreeSet;

use super::{Query, Report};

/// A report's filterable fields, trimmed and lowercased once when the reports load, so a filter
/// pass is only substring searches (it runs off the UI thread on a snapshot).
#[derive(Debug, Default, Eq, PartialEq)]
pub struct SearchIndex {
    rows: Vec<Row>,
}

#[derive(Debug, Eq, PartialEq)]
struct Row {
    game: String,
    trainer: String,
    tags: Vec<String>,
}

impl SearchIndex {
    /// The index of `reports`, in their order.
    pub fn new(reports: &[Report]) -> Self {
        Self {
            rows: reports
                .iter()
                .map(|report| Row {
                    game: normalize(&report.game),
                    trainer: normalize(&report.trainer),
                    tags: report
                        .platform_tags
                        .iter()
                        .map(|tag| normalize(tag))
                        .collect(),
                })
                .collect(),
        }
    }

    /// How many reports are indexed.
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// Whether nothing is indexed.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// The positions of the reports matching `query`, in report order. Each non-blank field is a
    /// trimmed, case-insensitive substring match; the platform matches when any tag does; a
    /// blank query matches every report.
    pub fn filter(&self, query: &Query) -> Vec<usize> {
        let (game, trainer, platform) = (
            normalize(&query.game),
            normalize(&query.trainer),
            normalize(&query.platform),
        );
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, row)| {
                row.game.contains(&game)
                    && row.trainer.contains(&trainer)
                    && (platform.is_empty() || row.tags.iter().any(|tag| tag.contains(&platform)))
            })
            .map(|(index, _)| index)
            .collect()
    }
}

fn normalize(value: &str) -> String {
    value.trim().to_lowercase()
}

/// The values the three filter fields suggest: every distinct non-blank value of the reports,
/// trimmed and sorted (Classic's `<datalist>` options).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Options {
    /// Game names.
    pub games: Vec<String>,
    /// Trainer names.
    pub trainers: Vec<String>,
    /// Platform tags.
    pub platforms: Vec<String>,
}

impl Options {
    /// The options of `reports`.
    pub fn of(reports: &[Report]) -> Self {
        Self {
            games: unique_sorted(reports.iter().map(|report| report.game.as_str())),
            trainers: unique_sorted(reports.iter().map(|report| report.trainer.as_str())),
            platforms: unique_sorted(
                reports
                    .iter()
                    .flat_map(|report| report.platform_tags.iter().map(String::as_str)),
            ),
        }
    }
}

/// Trimmed, de-duplicated and sorted without regard to case (the order `localeCompare` gives
/// ASCII text), ties broken by the exact text.
fn unique_sorted<'a>(values: impl Iterator<Item = &'a str>) -> Vec<String> {
    let distinct: BTreeSet<&str> = values
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .collect();
    let mut values: Vec<String> = distinct.into_iter().map(str::to_owned).collect();
    values.sort_by_cached_key(|value| (value.to_lowercase(), value.clone()));
    values
}

/// Classic's `selectPreview`: "Any" for nothing, the value for one, else "first +N more".
pub fn select_preview(values: &[&str]) -> String {
    match values {
        [] => "Any".to_owned(),
        [only] => (*only).to_owned(),
        [first, rest @ ..] => format!("{first} +{}", rest.len()),
    }
}
