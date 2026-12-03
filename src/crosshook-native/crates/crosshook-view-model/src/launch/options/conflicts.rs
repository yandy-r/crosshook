//! The conflict rules both curated catalogs share: the symmetric conflict
//! matrix (`buildConflictMatrix` in Classic's `optimization-catalog.ts`), the
//! enabled pairs that conflict, and the label helpers the panels print.
//!
//! The Command Arguments catalog ([`super::command_args`]) and the launch
//! optimization catalog ([`super::optimizations`]) differ in their entries,
//! not in these rules. Runtime-only: nothing persists.

use std::collections::{BTreeMap, BTreeSet};

/// The symmetric conflict matrix of one catalog.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConflictMatrix {
    conflicts: BTreeMap<String, Vec<String>>,
}

impl ConflictMatrix {
    /// The matrix of `entries`, each an `(id, conflicts_with)` pair.
    ///
    /// An entry's own conflicts are kept even when they name an id outside the
    /// catalog; the reverse direction is added only for known ids. A
    /// self-conflict is ignored.
    #[must_use]
    pub fn new<'a>(entries: impl IntoIterator<Item = (&'a str, &'a [String])> + Clone) -> Self {
        let known: BTreeSet<&str> = entries.clone().into_iter().map(|(id, _)| id).collect();
        let mut matrix: BTreeMap<String, BTreeSet<String>> = known
            .iter()
            .map(|id| ((*id).to_owned(), BTreeSet::new()))
            .collect();
        for (id, conflicts_with) in entries {
            for to in conflicts_with {
                if to == id {
                    continue;
                }
                if let Some(set) = matrix.get_mut(id) {
                    set.insert(to.clone());
                }
                if known.contains(to.as_str()) {
                    if let Some(set) = matrix.get_mut(to) {
                        set.insert(id.to_owned());
                    }
                }
            }
        }
        let conflicts = matrix
            .into_iter()
            .map(|(id, set)| (id, set.into_iter().collect()))
            .collect();
        Self { conflicts }
    }

    /// The ids `id` conflicts with (sorted; may name ids outside the catalog).
    #[must_use]
    pub fn conflicts_of(&self, id: &str) -> &[String] {
        self.conflicts.get(id).map_or(&[], Vec::as_slice)
    }

    /// The ids of `selected` other than `id` that conflict with it, in
    /// `selected` order (`getConflictingLaunchOptimizationIds`).
    #[must_use]
    pub fn blocking<'a>(&self, id: &str, selected: &[&'a str]) -> Vec<&'a str> {
        let conflicts = self.conflicts_of(id);
        selected
            .iter()
            .copied()
            .filter(|other| *other != id && conflicts.iter().any(|c| c == other))
            .collect()
    }

    /// The pairs of `selected` that conflict, each pair once, in `selected`
    /// order (`findLaunchOptimizationConflicts`).
    #[must_use]
    pub fn selected_conflicts(&self, selected: &[&str]) -> Vec<(String, String)> {
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for id in selected {
            for with in self.conflicts_of(id) {
                if !selected.contains(&with.as_str()) {
                    continue;
                }
                let mut key = [(*id).to_owned(), with.clone()];
                key.sort();
                if seen.insert(key) {
                    out.push(((*id).to_owned(), with.clone()));
                }
            }
        }
        out
    }

    /// The pairs of `selected` that conflict, lower id first, walked in
    /// `selected` order (the launch optimization panel's
    /// `findLaunchOptimizationConflicts`, which differs from the Command
    /// Arguments rule in [`Self::selected_conflicts`]).
    #[must_use]
    pub fn ordered_conflicts(&self, selected: &[&str]) -> Vec<(String, String)> {
        selected
            .iter()
            .flat_map(|id| {
                self.blocking(id, selected)
                    .into_iter()
                    .filter(move |other| id < other)
                    .map(move |other| ((*id).to_owned(), other.to_owned()))
            })
            .collect()
    }
}

/// The ids of `enabled` that `known` accepts, deduplicated, in order.
#[must_use]
pub fn selected_ids(enabled: &[String], known: impl Fn(&str) -> bool) -> Vec<&str> {
    let mut seen = BTreeSet::new();
    enabled
        .iter()
        .map(String::as_str)
        .filter(|id| known(id) && seen.insert(*id))
        .collect()
}

/// "A", "A or B", "A, B, or C" (`formatConflictLabels`).
#[must_use]
pub fn format_conflict_labels(labels: &[String]) -> String {
    match labels {
        [] => String::new(),
        [one] => one.clone(),
        [a, b] => format!("{a} or {b}"),
        [rest @ .., last] => format!("{}, or {last}", rest.join(", ")),
    }
}

/// "1 enabled argument", "2 enabled arguments" (`formatCountLabel`).
#[must_use]
pub fn count_label(count: usize, singular: &str, plural: &str) -> String {
    format!("{count} {}", if count == 1 { singular } else { plural })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|id| (*id).to_owned()).collect()
    }

    #[test]
    fn the_matrix_is_symmetric_for_known_ids_and_keeps_unknown_ones_one_way() {
        let a = ids(&["b", "ghost", "a"]);
        let b = ids(&[]);
        let matrix = ConflictMatrix::new([("a", a.as_slice()), ("b", b.as_slice())]);
        assert_eq!(matrix.conflicts_of("a"), ["b", "ghost"]);
        assert_eq!(matrix.conflicts_of("b"), ["a"]);
        assert!(matrix.conflicts_of("ghost").is_empty());
    }

    #[test]
    fn blocking_and_pairs_follow_the_selection_order() {
        let a = ids(&["b", "c"]);
        let none = ids(&[]);
        let matrix = ConflictMatrix::new([
            ("a", a.as_slice()),
            ("b", none.as_slice()),
            ("c", none.as_slice()),
        ]);
        assert_eq!(matrix.blocking("a", &["c", "b", "a"]), ["c", "b"]);
        assert_eq!(
            matrix.selected_conflicts(&["c", "a", "b"]),
            [
                ("c".to_owned(), "a".to_owned()),
                ("a".to_owned(), "b".to_owned())
            ]
        );
    }

    #[test]
    fn ordered_pairs_put_the_lower_id_first() {
        let a = ids(&["b", "c"]);
        let none = ids(&[]);
        let matrix = ConflictMatrix::new([
            ("a", a.as_slice()),
            ("b", none.as_slice()),
            ("c", none.as_slice()),
        ]);
        assert_eq!(
            matrix.ordered_conflicts(&["c", "b", "a"]),
            [
                ("a".to_owned(), "c".to_owned()),
                ("a".to_owned(), "b".to_owned())
            ]
        );
    }

    #[test]
    fn selected_ids_drop_unknown_and_repeated_ids() {
        let enabled = ids(&["a", "x", "a", "b"]);
        assert_eq!(selected_ids(&enabled, |id| id != "x"), ["a", "b"]);
    }

    #[test]
    fn labels_join_as_classic_prints_them() {
        assert_eq!(format_conflict_labels(&[]), "");
        assert_eq!(format_conflict_labels(&ids(&["A"])), "A");
        assert_eq!(format_conflict_labels(&ids(&["A", "B"])), "A or B");
        assert_eq!(format_conflict_labels(&ids(&["A", "B", "C"])), "A, B, or C");
        assert_eq!(count_label(1, "option", "options"), "1 option");
        assert_eq!(count_label(0, "option", "options"), "0 options");
    }
}
