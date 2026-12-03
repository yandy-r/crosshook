//! The collection preset import review (Classic
//! `CollectionImportReviewModal.tsx`): what the file brings, the answers the
//! user gives, and when Import is allowed.
//!
//! Pure data. Every string here came from an untrusted file except the local
//! profile names; the view sanitizes what it draws.

/// One local profile an ambiguous entry could be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportCandidate {
    /// The local profile name (what is stored).
    pub profile: String,
    /// `profile — game` as Classic lists it.
    pub label: String,
}

/// A file entry that matches several local profiles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AmbiguousEntry {
    /// The entry's game name, or its Steam App ID, or `Unknown`.
    pub label: String,
    /// Its Steam App ID, or `—`.
    pub steam_app_id: String,
    /// The local profiles it matches.
    pub candidates: Vec<ImportCandidate>,
}

/// Everything the review shows about a preset file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportReview {
    /// The preset's collection name.
    pub name: String,
    /// The preset's description.
    pub description: Option<String>,
    /// `(local profile, entry label)` of each matched entry.
    pub matched: Vec<(String, String)>,
    /// Entries to resolve.
    pub ambiguous: Vec<AmbiguousEntry>,
    /// Labels of entries that match nothing (skipped).
    pub unmatched: Vec<String>,
    /// Every launch default the preset sets, one `key = value` line each; empty when none.
    pub defaults: Vec<String>,
}

/// The answer for one ambiguous entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    /// Not answered yet (Classic `Choose…`).
    Unset,
    /// Skip the entry.
    Skip,
    /// Add this candidate (index into the entry's candidates).
    Profile(usize),
}

/// The review's editable answers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportDraft {
    /// The collection name to create.
    pub name: String,
    /// The description to store.
    pub description: String,
    /// One answer per ambiguous entry.
    pub picks: Vec<Pick>,
}

impl ImportDraft {
    /// The answers a fresh review starts with (Classic: the file's name and
    /// description, every entry unanswered).
    #[must_use]
    pub fn from_review(review: &ImportReview) -> Self {
        Self {
            name: review.name.clone(),
            description: review
                .description
                .clone()
                .unwrap_or_default()
                .trim()
                .to_owned(),
            picks: vec![Pick::Unset; review.ambiguous.len()],
        }
    }

    /// Whether Import may run: a name, and every ambiguous entry answered.
    #[must_use]
    pub fn ready(&self, review: &ImportReview) -> bool {
        !self.name.trim().is_empty()
            && self.picks.len() == review.ambiguous.len()
            && self.picks.iter().all(|pick| *pick != Pick::Unset)
    }

    /// The answers as the service takes them: a candidate's profile name, or
    /// `None` to skip.
    #[must_use]
    pub fn resolutions(&self, review: &ImportReview) -> Vec<Option<String>> {
        review
            .ambiguous
            .iter()
            .zip(&self.picks)
            .map(|(entry, pick)| match pick {
                Pick::Profile(index) => entry
                    .candidates
                    .get(*index)
                    .map(|candidate| candidate.profile.clone()),
                Pick::Unset | Pick::Skip => None,
            })
            .collect()
    }

    /// The description to store; blank is none.
    #[must_use]
    pub fn description(&self) -> Option<String> {
        let text = self.description.trim();
        (!text.is_empty()).then(|| text.to_owned())
    }
}

/// The summary lines (Classic's "Import summary" list).
#[must_use]
pub fn summary(review: &ImportReview) -> [String; 4] {
    [
        format!("Matched: {}", review.matched.len()),
        format!("Ambiguous: {}", review.ambiguous.len()),
        format!("Unmatched: {}", review.unmatched.len()),
        format!(
            "Defaults: {}",
            if review.defaults.is_empty() {
                "none"
            } else {
                "included"
            }
        ),
    ]
}

/// The inline name error, if the name is taken (ignoring case) by one of `existing`.
#[must_use]
pub fn name_taken(name: &str, existing: &[String]) -> Option<String> {
    let wanted = name.trim().to_lowercase();
    existing
        .iter()
        .any(|taken| taken.trim().to_lowercase() == wanted)
        .then(|| format!("A collection named \"{}\" already exists.", name.trim()))
}

#[cfg(test)]
mod tests;
