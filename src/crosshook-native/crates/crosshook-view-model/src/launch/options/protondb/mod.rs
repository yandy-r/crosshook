//! ProtonDB guidance in the Environment sub-tab: the lookup card (tier,
//! summary, banners, community recommendation groups), "Apply Suggested Env
//! Vars" with its overwrite confirmation, and the smart suggestions
//! (Enable / Apply / Overwrite / Dismiss).
//!
//! Parity oracles: React `ProtonDbLookupCard.tsx`,
//! `ProtonDbOverwriteConfirmation.tsx`, `useProtonDbLookup.ts`,
//! `useProtonDbSuggestions.ts`, `useProtonDbApply.ts` and `utils/protondb.ts`.
//!
//! ProtonDB text is untrusted: it is shown as plain text and copied, never
//! run. A suggestion is applied only on an explicit user action, and the
//! accept path re-validates it in `crosshook-app` (`ProfileWriter::
//! accept_protondb_suggestion`). Everything here is runtime-only.

#[cfg(feature = "app")]
mod app;
mod display;
mod guidance;
mod merge;

#[cfg(test)]
mod guidance_tests;
#[cfg(test)]
mod tests;

pub use display::{
    banner, format_relative_time, format_tier_label, meta_items, stale_badge, state_label,
    supporting_text, tier_tone, Banner, MetaItem, TierTone, COMMUNITY_EMPTY, COMMUNITY_TITLE,
    OVERWRITE_COPY, OVERWRITE_TITLE, SMART_STALE, SMART_TITLE, SUBTITLE, TITLE,
};
pub use guidance::{
    OverwriteResolution, PendingOverwrite, ProtonDbEffect, ProtonDbGuidance, ProtonDbIntent,
    STATUS_HOLD_MS,
};
pub use merge::{
    apply_group, apply_status_message, merge_env_group, EnvConflict, EnvMerge, GroupApply,
};

/// Where the lookup stands (`ProtonDbLookupState`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LookupState {
    /// No Steam App ID.
    #[default]
    Idle,
    /// A lookup runs.
    Loading,
    /// Fresh data.
    Ready,
    /// Cached data after a failed live lookup.
    Stale,
    /// Nothing to show.
    Unavailable,
}

/// The cache facts the card shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CacheInfo {
    /// When the data was fetched (RFC 3339), blank when unknown.
    pub fetched_at: String,
    /// The data came from the local metadata cache.
    pub from_cache: bool,
}

/// One suggested environment variable of a recommendation group.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EnvSuggestion {
    /// Variable name.
    pub key: String,
    /// Value.
    pub value: String,
    /// Where it came from.
    pub source_label: String,
    /// How many reports back it.
    pub supporting_report_count: Option<u32>,
}

/// One launch-options text of a group (copy only).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LaunchOptionText {
    /// The text (untrusted).
    pub text: String,
    /// Where it came from.
    pub source_label: String,
    /// How many reports back it.
    pub supporting_report_count: Option<u32>,
}

/// One advisory note of a group.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Note {
    /// The note (untrusted plain text).
    pub text: String,
    /// Where it came from.
    pub source_label: String,
}

/// One community recommendation group.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RecommendationGroup {
    /// Stable id, when the backend gives one.
    pub group_id: String,
    /// Title.
    pub title: String,
    /// Summary line.
    pub summary: String,
    /// Notes.
    pub notes: Vec<Note>,
    /// Suggested environment variables.
    pub env_vars: Vec<EnvSuggestion>,
    /// Launch-options texts.
    pub launch_options: Vec<LaunchOptionText>,
}

impl RecommendationGroup {
    /// Classic's group key: the trimmed id, else the trimmed title, else
    /// `group-<index>`.
    #[must_use]
    pub fn key(&self, index: usize) -> String {
        [self.group_id.trim(), self.title.trim()]
            .into_iter()
            .find(|part| !part.is_empty())
            .map_or_else(|| format!("group-{index}"), str::to_owned)
    }
}

/// The ProtonDB summary of a Steam App ID.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Snapshot {
    /// Tier id (`gold`, `platinum`, …, or any other string).
    pub tier: String,
    /// Best reported tier.
    pub best_reported_tier: Option<String>,
    /// Trending tier.
    pub trending_tier: Option<String>,
    /// Score.
    pub score: Option<f32>,
    /// Confidence.
    pub confidence: Option<String>,
    /// Report count.
    pub total_reports: Option<u32>,
    /// Community recommendation groups.
    pub groups: Vec<RecommendationGroup>,
    /// The ProtonDB page.
    pub source_url: String,
    /// When it was fetched (RFC 3339).
    pub fetched_at: String,
}

/// A lookup result.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LookupResult {
    /// State.
    pub state: LookupState,
    /// Cache facts.
    pub cache: Option<CacheInfo>,
    /// The summary, when there is one.
    pub snapshot: Option<Snapshot>,
}

/// How a smart suggestion relates to the profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuggestionStatus {
    /// Not in the profile.
    New,
    /// Already in the profile.
    AlreadyApplied,
    /// The profile has another value.
    Conflict,
    /// Dismissed.
    Dismissed,
}

/// A suggested optimization from the catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogSuggestion {
    /// Optimization catalog id.
    pub entry_id: String,
    /// Label.
    pub label: String,
    /// Description.
    pub description: String,
    /// Status.
    pub status: SuggestionStatus,
    /// Reports that back it.
    pub supporting_report_count: u32,
}

/// A suggested raw environment variable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvVarSuggestion {
    /// Name.
    pub key: String,
    /// Value.
    pub value: String,
    /// Status.
    pub status: SuggestionStatus,
    /// Reports that back it.
    pub supporting_report_count: u32,
}

/// The smart suggestions for one profile and game.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SuggestionSet {
    /// Catalog optimizations.
    pub catalog: Vec<CatalogSuggestion>,
    /// Raw environment variables.
    pub env_vars: Vec<EnvVarSuggestion>,
    /// Based on cached data.
    pub is_stale: bool,
}

impl SuggestionSet {
    /// The catalog suggestions shown (not dismissed).
    #[must_use]
    pub fn visible_catalog(&self) -> Vec<&CatalogSuggestion> {
        self.catalog
            .iter()
            .filter(|item| item.status != SuggestionStatus::Dismissed)
            .collect()
    }

    /// The environment suggestions shown (not dismissed).
    #[must_use]
    pub fn visible_env_vars(&self) -> Vec<&EnvVarSuggestion> {
        self.env_vars
            .iter()
            .filter(|item| item.status != SuggestionStatus::Dismissed)
            .collect()
    }

    /// Drops the suggestion `key` (a catalog id or a variable name), as
    /// Classic's optimistic dismiss does.
    pub fn remove(&mut self, key: &str) {
        self.catalog.retain(|item| item.entry_id != key);
        self.env_vars.retain(|item| item.key != key);
    }
}

/// A suggestion the user chose to accept (`SuggestionAcceptance`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Acceptance {
    /// "Enable" a catalog optimization.
    Catalog {
        /// Optimization catalog id.
        entry_id: String,
    },
    /// "Apply" or "Overwrite" an environment variable.
    EnvVar {
        /// Name.
        key: String,
        /// Value.
        value: String,
    },
}

/// The env pairs of each optimization catalog entry: ProtonDB variables that
/// match one are enabled as that optimization instead of a raw variable.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CatalogEnvIndex(std::collections::BTreeMap<(String, String), String>);

impl CatalogEnvIndex {
    /// An index over `(entry id, env pairs)`; a later entry wins a shared pair,
    /// as Classic's `Map` does.
    #[must_use]
    pub fn new(entries: impl IntoIterator<Item = (String, Vec<(String, String)>)>) -> Self {
        let mut index = std::collections::BTreeMap::new();
        for (id, pairs) in entries {
            for pair in pairs {
                index.insert(pair, id.clone());
            }
        }
        Self(index)
    }

    /// The optimization `key=value` belongs to.
    #[must_use]
    pub fn entry_for(&self, key: &str, value: &str) -> Option<&str> {
        self.0
            .get(&(key.to_owned(), value.to_owned()))
            .map(String::as_str)
    }
}
