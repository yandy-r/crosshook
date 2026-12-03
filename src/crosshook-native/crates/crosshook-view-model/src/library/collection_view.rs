//! The collection view modal (Classic `CollectionViewModal.tsx`): the header's
//! count line, the member search, and the empty-state text.
//!
//! Pure selectors over plain data: the shell reads the members fresh when the
//! modal opens and after each collections change.

/// A collection member as the view modal lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectionMember {
    /// Profile name (the member key).
    pub name: String,
    /// The profile's game name, when the Library knows it.
    pub game: Option<String>,
}

/// Shown when the collection has no members (Classic wording).
pub const NO_MEMBERS: &str =
    "No profiles in this collection yet. Use a library card's menu to add one.";
/// Shown when no member matches the search (Classic wording).
pub const NO_MATCHES: &str = "No profiles match your search.";

/// The header line under the title: `N profile(s)`, then ` · description`
/// when there is one (Classic `CollectionViewModal` header).
#[must_use]
pub fn count_line(profile_count: usize, description: Option<&str>) -> String {
    let plural = if profile_count == 1 { "" } else { "s" };
    match description.map(str::trim).filter(|text| !text.is_empty()) {
        Some(text) => format!("{profile_count} profile{plural} · {text}"),
        None => format!("{profile_count} profile{plural}"),
    }
}

/// The members matching `query`: case-insensitive substring of the profile
/// name or the game name; a blank query keeps every member (Classic
/// `useLibraryProfiles`).
#[must_use]
pub fn filter_members(members: &[CollectionMember], query: &str) -> Vec<CollectionMember> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return members.to_vec();
    }
    members
        .iter()
        .filter(|member| {
            member.name.to_lowercase().contains(&query)
                || member
                    .game
                    .as_deref()
                    .is_some_and(|game| game.to_lowercase().contains(&query))
        })
        .cloned()
        .collect()
}

/// The empty-state text, or `None` when there are rows to show.
#[must_use]
pub fn empty_text(total: usize, shown: usize) -> Option<&'static str> {
    match (total, shown) {
        (0, _) => Some(NO_MEMBERS),
        (_, 0) => Some(NO_MATCHES),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(name: &str, game: Option<&str>) -> CollectionMember {
        CollectionMember {
            name: name.to_owned(),
            game: game.map(str::to_owned),
        }
    }

    #[test]
    fn the_count_line_pluralizes_and_appends_a_description() {
        assert_eq!(count_line(0, None), "0 profiles");
        assert_eq!(count_line(1, None), "1 profile");
        assert_eq!(count_line(2, Some("  ")), "2 profiles");
        assert_eq!(count_line(3, Some(" Co-op ")), "3 profiles · Co-op");
    }

    #[test]
    fn the_search_matches_name_or_game_ignoring_case_and_blanks() {
        let all = [
            member("elden-ring-seamless", Some("ELDEN RING")),
            member("witcher", Some("The Witcher 3")),
            member("orphan", None),
        ];
        assert_eq!(filter_members(&all, "   "), all.to_vec());
        assert_eq!(filter_members(&all, "Elden"), vec![all[0].clone()]);
        assert_eq!(filter_members(&all, "witcher 3"), vec![all[1].clone()]);
        assert_eq!(filter_members(&all, "PHAN"), vec![all[2].clone()]);
        assert!(filter_members(&all, "zelda").is_empty());
    }

    #[test]
    fn the_empty_text_tells_an_empty_collection_from_no_matches() {
        assert_eq!(empty_text(0, 0), Some(NO_MEMBERS));
        assert_eq!(empty_text(3, 0), Some(NO_MATCHES));
        assert_eq!(empty_text(3, 1), None);
    }
}
