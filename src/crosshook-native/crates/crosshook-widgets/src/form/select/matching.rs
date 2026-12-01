//! Toolkit-free option matching for [`super::Select`] and [`crate::form::Combobox`]: type-ahead,
//! filtering and highlight movement.

use std::time::{Duration, Instant};

use super::SelectOption;

/// How long a pause ends a type-ahead word.
pub(in crate::form) const TYPE_AHEAD_RESET: Duration = Duration::from_secs(1);

/// The option a type-ahead `query` picks, given the `current` selected or highlighted option.
///
/// Matching is a case-insensitive prefix match on the label, wrapping past the end and skipping
/// disabled options. A query of one character repeated (`"b"`, `"bb"`, ...) cycles through the
/// options starting with that character, beginning after `current` (native select behaviour);
/// a longer word searches from `current` itself, so the option already picked keeps matching as
/// the word grows.
pub fn type_ahead_match<V>(
    options: &[SelectOption<V>],
    query: &str,
    current: Option<usize>,
) -> Option<usize> {
    let query = query.to_lowercase();
    let first = query.chars().next()?;
    let cycling = query.chars().all(|c| c == first);
    let (prefix, from) = if cycling {
        (first.to_string(), current.map_or(0, |i| i + 1))
    } else {
        (query, current.unwrap_or(0))
    };
    let len = options.len();
    (0..len).map(|k| (from + k) % len).find(|&i| {
        let option = &options[i];
        !option.disabled && option.label.to_lowercase().starts_with(&prefix)
    })
}

/// The indices of the options whose label contains `query`, case-insensitively: prefix matches
/// first, then other substring matches, each in their original order. An empty (or blank) query
/// returns every option.
pub fn filter_options<V>(options: &[SelectOption<V>], query: &str) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return (0..options.len()).collect();
    }
    let labels: Vec<String> = options.iter().map(|o| o.label.to_lowercase()).collect();
    let prefix = labels
        .iter()
        .enumerate()
        .filter(|(_, label)| label.starts_with(&query))
        .map(|(i, _)| i);
    let inner = labels
        .iter()
        .enumerate()
        .filter(|(_, label)| !label.starts_with(&query) && label.contains(&query))
        .map(|(i, _)| i);
    prefix.chain(inner).collect()
}

/// A highlight move in an open list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::form) enum Move {
    Next,
    Prev,
    First,
    Last,
}

/// The row `mv` highlights in a list whose rows are disabled as `disabled` says. Disabled rows
/// are skipped; Next and Prev stop at the ends. A `current` past the end counts as none. `None`
/// when no row is enabled.
pub(in crate::form) fn moved(disabled: &[bool], current: Option<usize>, mv: Move) -> Option<usize> {
    let enabled = |i: &usize| !disabled[*i];
    let current = current.filter(|&at| at < disabled.len());
    let mut all = 0..disabled.len();
    match (mv, current) {
        (Move::First, _) | (Move::Next, None) => all.find(enabled),
        (Move::Last, _) | (Move::Prev, None) => all.rev().find(enabled),
        (Move::Next, Some(at)) => (at + 1..disabled.len()).find(enabled).or(Some(at)),
        (Move::Prev, Some(at)) => (0..at).rev().find(enabled).or(Some(at)),
    }
}

/// The characters typed for type-ahead, reset after a [`TYPE_AHEAD_RESET`] pause.
#[derive(Debug, Default)]
pub(in crate::form) struct TypeAhead {
    query: String,
    last: Option<Instant>,
}

impl TypeAhead {
    /// Adds `text` typed at `now` and returns the query so far.
    pub(in crate::form) fn push(&mut self, text: &str, now: Instant) -> &str {
        let stale = self
            .last
            .is_none_or(|last| now.saturating_duration_since(last) >= TYPE_AHEAD_RESET);
        if stale {
            self.query.clear();
        }
        self.query.push_str(text);
        self.last = Some(now);
        &self.query
    }
}
