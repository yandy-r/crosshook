//! Collection assignment from a Library card's context menu (Classic
//! `CollectionAssignMenu.tsx`): which collections a game is in, the toggle each
//! row stands for, and the check on a new collection's name.
//!
//! Pure selectors over plain data. The Library reads the collections and the
//! game's memberships fresh each time the menu opens, so nothing here is cached
//! between opens and no event is needed to keep it current.

/// A collection as the menu shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectionSummary {
    /// Stable id (`collections.collection_id`).
    pub id: String,
    /// Display name, unique in the store.
    pub name: String,
}

/// A collection as the sidebar shows it (Classic `CollectionRow`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectionRow {
    /// Stable id (`collections.collection_id`).
    pub id: String,
    /// Display name, unique in the store.
    pub name: String,
    /// Optional description.
    pub description: Option<String>,
    /// Number of member profiles.
    pub profile_count: usize,
}

/// Longest collection name the sidebar shows whole (Classic
/// `CollectionsSidebar`).
pub const SIDEBAR_NAME_CHARS: usize = 24;

/// The one-letter avatar of a sidebar row: the uppercased first character of
/// the trimmed name, or `?` for a blank name (Classic `collectionInitial`).
#[must_use]
pub fn collection_initial(name: &str) -> String {
    match name.trim().chars().next() {
        Some(first) => first.to_uppercase().collect(),
        None => "?".to_owned(),
    }
}

/// The sidebar's visible name: trimmed, truncated to [`SIDEBAR_NAME_CHARS`]
/// with an ellipsis (Classic `formatCollectionLabel`).
#[must_use]
pub fn sidebar_label(name: &str) -> String {
    let trimmed = name.trim();
    if trimmed.chars().count() <= SIDEBAR_NAME_CHARS {
        return trimmed.to_owned();
    }
    let head: String = trimmed.chars().take(SIDEBAR_NAME_CHARS - 1).collect();
    format!("{}...", head.trim_end())
}

/// Normalizes an edited description: blank becomes `None` (Classic trims).
#[must_use]
pub fn normalized_description(value: &str) -> Option<String> {
    let trimmed = value.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// Checks a create/edit name against the store rules, ignoring the row with
/// `self_id` when editing. Empty is refused; duplicates are case-sensitive
/// in the store but Classic's import apply compared case-insensitively, so
/// create/edit keeps the store rule (case-sensitive) via
/// [`check_new_collection_name`].
#[must_use]
pub fn check_collection_name(
    value: &str,
    existing: &[CollectionSummary],
    self_id: Option<&str>,
) -> NewCollectionName {
    let others: Vec<CollectionSummary> = existing
        .iter()
        .filter(|row| Some(row.id.as_str()) != self_id)
        .cloned()
        .collect();
    check_new_collection_name(value, &others)
}

/// One row of the assignment menu: a collection and whether the game is in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectionChoice {
    /// Collection id.
    pub id: String,
    /// Collection name.
    pub name: String,
    /// Whether the game already belongs to it; choosing the row removes it.
    pub member: bool,
}

impl CollectionChoice {
    /// The row's visible text and accessible name: the action choosing it takes.
    #[must_use]
    pub fn label(&self) -> String {
        if self.member {
            format!("Remove from {}", self.name)
        } else {
            format!("Add to {}", self.name)
        }
    }
}

/// Most collection rows one menu shows. The menu also holds a divider and New
/// collection, and the overlay layer caps a menu at 128 items.
pub const MAX_COLLECTION_CHOICES: usize = 120;

/// The menu rows for a game, in the store's order, marking the collections
/// whose id is in `member_of`. At most [`MAX_COLLECTION_CHOICES`] rows.
#[must_use]
pub fn collection_choices(
    collections: &[CollectionSummary],
    member_of: &[String],
) -> Vec<CollectionChoice> {
    collections
        .iter()
        .take(MAX_COLLECTION_CHOICES)
        .map(|collection| CollectionChoice {
            id: collection.id.clone(),
            name: collection.name.clone(),
            member: member_of.contains(&collection.id),
        })
        .collect()
}

/// Whether a typed name can become a new collection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewCollectionName {
    /// Blank after trimming.
    Empty,
    /// Another collection already has this (trimmed) name.
    Taken(String),
    /// The trimmed name to create.
    Ok(String),
}

impl NewCollectionName {
    /// The message to show under the field, if any. Nothing is shown for an
    /// empty field: the Create button stays disabled instead.
    #[must_use]
    pub fn error(&self) -> Option<String> {
        match self {
            Self::Taken(name) => Some(format!("A collection named ‘{name}’ already exists.")),
            Self::Empty | Self::Ok(_) => None,
        }
    }
}

/// Checks `value` against the store's rules: names are trimmed, must not be
/// empty and are unique (case-sensitive, as the `collections.name` column is).
#[must_use]
pub fn check_new_collection_name(value: &str, existing: &[CollectionSummary]) -> NewCollectionName {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        NewCollectionName::Empty
    } else if existing.iter().any(|collection| collection.name == trimmed) {
        NewCollectionName::Taken(trimmed.to_owned())
    } else {
        NewCollectionName::Ok(trimmed.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(id: &str, name: &str) -> CollectionSummary {
        CollectionSummary {
            id: id.into(),
            name: name.into(),
        }
    }

    #[test]
    fn choices_keep_store_order_and_mark_memberships() {
        let all = [summary("b", "RPGs"), summary("a", "Couch co-op")];
        let choices = collection_choices(&all, &["a".to_owned()]);
        let rows: Vec<(String, bool)> = choices.iter().map(|c| (c.label(), c.member)).collect();
        assert_eq!(
            rows,
            [
                ("Add to RPGs".to_owned(), false),
                ("Remove from Couch co-op".to_owned(), true),
            ]
        );
    }

    #[test]
    fn unknown_member_ids_are_ignored() {
        let choices = collection_choices(&[summary("a", "A")], &["gone".to_owned()]);
        assert!(!choices[0].member);
    }

    #[test]
    fn choices_are_capped_so_the_menu_always_fits() {
        let all: Vec<_> = (0..MAX_COLLECTION_CHOICES + 5)
            .map(|i| summary(&i.to_string(), &format!("C{i}")))
            .collect();
        assert_eq!(collection_choices(&all, &[]).len(), MAX_COLLECTION_CHOICES);
    }

    #[test]
    fn sidebar_rows_truncate_and_initial() {
        assert_eq!(collection_initial("  rpgs"), "R");
        assert_eq!(collection_initial("   "), "?");
        assert_eq!(sidebar_label(" Short "), "Short");
        let long = "a".repeat(30);
        assert_eq!(sidebar_label(&long).chars().count(), 26);
        assert!(sidebar_label(&long).ends_with("..."));
        assert_eq!(normalized_description("  x  ").as_deref(), Some("x"));
        assert_eq!(normalized_description("   "), None);
    }

    #[test]
    fn edit_name_ignores_itself() {
        let existing = [summary("a", "RPGs"), summary("b", "Co-op")];
        assert_eq!(
            check_collection_name("RPGs", &existing, Some("a")),
            NewCollectionName::Ok("RPGs".into())
        );
        assert_eq!(
            check_collection_name("Co-op", &existing, Some("a")),
            NewCollectionName::Taken("Co-op".into())
        );
    }

    #[test]
    fn new_names_are_trimmed_and_must_be_unique_and_non_empty() {
        let existing = [summary("a", "RPGs")];
        assert_eq!(
            check_new_collection_name("   ", &existing),
            NewCollectionName::Empty
        );
        assert_eq!(check_new_collection_name("   ", &existing).error(), None);
        let taken = check_new_collection_name(" RPGs ", &existing);
        assert_eq!(taken, NewCollectionName::Taken("RPGs".into()));
        assert_eq!(
            taken.error().as_deref(),
            Some("A collection named ‘RPGs’ already exists.")
        );
        // The store compares names case-sensitively, so a different case is a new name.
        assert_eq!(
            check_new_collection_name(" rpgs ", &existing),
            NewCollectionName::Ok("rpgs".into())
        );
    }
}
