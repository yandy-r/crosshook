use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::launch::catalog::OptimizationEntry;
use crate::profile::GameProfile;

use super::aggregation::{is_reserved_env_key, is_safe_env_key, is_safe_env_value};
use super::models::{ProtonDbLookupResult, ProtonDbTier};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SuggestionStatus {
    New,
    AlreadyApplied,
    Conflict,
    Dismissed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogSuggestionItem {
    pub catalog_entry_id: String,
    pub label: String,
    pub description: String,
    pub env_pairs: Vec<[String; 2]>,
    pub status: SuggestionStatus,
    pub supporting_report_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvVarSuggestionItem {
    pub key: String,
    pub value: String,
    pub status: SuggestionStatus,
    pub supporting_report_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchOptionSuggestionItem {
    pub raw_text: String,
    pub supporting_report_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProtonDbSuggestionSet {
    pub catalog_suggestions: Vec<CatalogSuggestionItem>,
    pub env_var_suggestions: Vec<EnvVarSuggestionItem>,
    pub launch_option_suggestions: Vec<LaunchOptionSuggestionItem>,
    pub tier: ProtonDbTier,
    pub total_reports: u32,
    pub is_stale: bool,
}

impl Default for ProtonDbSuggestionSet {
    fn default() -> Self {
        Self {
            catalog_suggestions: Vec::new(),
            env_var_suggestions: Vec::new(),
            launch_option_suggestions: Vec::new(),
            tier: ProtonDbTier::Unknown,
            total_reports: 0,
            is_stale: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AcceptSuggestionRequest {
    #[serde(rename_all = "camelCase")]
    Catalog {
        profile_name: String,
        catalog_entry_id: String,
    },
    #[serde(rename_all = "camelCase")]
    EnvVar {
        profile_name: String,
        env_key: String,
        env_value: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcceptSuggestionResult {
    pub updated_profile: GameProfile,
    pub applied_keys: Vec<String>,
    pub toggled_option_ids: Vec<String>,
}

/// Validates a proposed env var key and value for safety at write time.
///
/// Returns `true` only when the key and value pass all safety checks:
/// - key conforms to the safe env key format (`is_safe_env_key`)
/// - value conforms to the safe env value format (`is_safe_env_value`)
/// - key is not in the reserved keys list
/// - key does not start with a blocked prefix
///
/// Call this at write time in the accept command — do NOT trust cached
/// suggestion data without re-validating.
pub fn validate_env_suggestion(key: &str, value: &str) -> bool {
    is_safe_env_key(key) && is_safe_env_value(value) && !is_reserved_env_key(key)
}

/// Maps (env_key, env_value) -> catalog_entry_id for catalog-matching.
/// Match on full key+value pair, NOT key alone.
fn build_catalog_env_index(catalog: &[OptimizationEntry]) -> HashMap<(String, String), String> {
    let mut index = HashMap::new();
    for entry in catalog {
        for pair in &entry.env {
            index.insert((pair[0].clone(), pair[1].clone()), entry.id.clone());
        }
    }
    index
}

/// Find a catalog entry by ID.
fn find_catalog_entry<'a>(
    catalog: &'a [OptimizationEntry],
    id: &str,
) -> Option<&'a OptimizationEntry> {
    catalog.iter().find(|e| e.id == id)
}

/// Non-catalog env var suggestions merged across recommendation groups.
///
/// Recommendation groups hold disjoint sets of reports (one group per full
/// env-set signature), so the same `KEY=value` seen in several groups is
/// counted once with the reports of every group summed. Insertion order is
/// kept so ties resolve to the pair seen first (groups arrive sorted by
/// report count).
#[derive(Default)]
struct EnvVarCandidates {
    pairs: Vec<(String, String, u32)>,
    index: HashMap<(String, String), usize>,
}

impl EnvVarCandidates {
    fn add(&mut self, key: &str, value: &str, report_count: u32) {
        let pair = (key.to_string(), value.to_string());
        if let Some(&position) = self.index.get(&pair) {
            let count = &mut self.pairs[position].2;
            *count = count.saturating_add(report_count);
            return;
        }
        self.index.insert(pair, self.pairs.len());
        self.pairs
            .push((key.to_string(), value.to_string(), report_count));
    }

    /// Keeps one value per key: the one with the most supporting reports, the
    /// first seen on a tie. A key is one suggestion row, keyed and dismissed by
    /// its name, so two values for it would be contradictory duplicate rows.
    fn into_one_value_per_key(self) -> Vec<(String, String, u32)> {
        let mut best_by_key: HashMap<String, usize> = HashMap::new();
        let mut kept: Vec<(String, String, u32)> = Vec::new();
        for (key, value, count) in self.pairs {
            match best_by_key.get(&key) {
                Some(&position) => {
                    if count > kept[position].2 {
                        kept[position] = (key, value, count);
                    }
                }
                None => {
                    best_by_key.insert(key.clone(), kept.len());
                    kept.push((key, value, count));
                }
            }
        }
        kept
    }
}

pub fn derive_suggestions(
    lookup: &ProtonDbLookupResult,
    profile: &GameProfile,
    catalog: &[OptimizationEntry],
    dismissed_keys: &HashSet<String>,
) -> ProtonDbSuggestionSet {
    let snapshot = match &lookup.snapshot {
        Some(s) => s,
        None => return ProtonDbSuggestionSet::default(),
    };

    let catalog_env_index = build_catalog_env_index(catalog);
    let enabled_option_ids = &profile.launch.optimizations.enabled_option_ids;
    let custom_env_vars = &profile.launch.custom_env_vars;

    let mut catalog_suggestions: Vec<CatalogSuggestionItem> = Vec::new();
    let mut env_var_suggestions: Vec<EnvVarSuggestionItem> = Vec::new();
    let mut launch_option_suggestions: Vec<LaunchOptionSuggestionItem> = Vec::new();
    let mut seen_catalog_entry_ids: HashSet<String> = HashSet::new();
    let mut env_var_candidates = EnvVarCandidates::default();

    for group in &snapshot.recommendation_groups {
        for env_var in &group.env_vars {
            let key = &env_var.key;
            let value = &env_var.value;
            let report_count = env_var.supporting_report_count.unwrap_or(1);

            if let Some(catalog_entry_id) = catalog_env_index.get(&(key.clone(), value.clone())) {
                // Already seen this catalog entry — skip duplicates, keep highest count (first).
                if seen_catalog_entry_ids.contains(catalog_entry_id) {
                    continue;
                }
                seen_catalog_entry_ids.insert(catalog_entry_id.clone());

                let entry = match find_catalog_entry(catalog, catalog_entry_id) {
                    Some(e) => e,
                    None => continue,
                };

                let status = if dismissed_keys.contains(catalog_entry_id) {
                    SuggestionStatus::Dismissed
                } else if enabled_option_ids.contains(catalog_entry_id) {
                    SuggestionStatus::AlreadyApplied
                } else {
                    SuggestionStatus::New
                };

                catalog_suggestions.push(CatalogSuggestionItem {
                    catalog_entry_id: catalog_entry_id.clone(),
                    label: entry.label.clone(),
                    description: entry.description.clone(),
                    env_pairs: entry.env.clone(),
                    status,
                    supporting_report_count: report_count,
                });
            } else {
                env_var_candidates.add(key, value, report_count);
            }
        }

        for launch_option in &group.launch_options {
            launch_option_suggestions.push(LaunchOptionSuggestionItem {
                raw_text: launch_option.text.clone(),
                supporting_report_count: launch_option.supporting_report_count.unwrap_or(1),
            });
        }
    }

    for (key, value, report_count) in env_var_candidates.into_one_value_per_key() {
        let status = if dismissed_keys.contains(&key) {
            SuggestionStatus::Dismissed
        } else if let Some(existing_value) = custom_env_vars.get(&key) {
            if *existing_value == value {
                SuggestionStatus::AlreadyApplied
            } else {
                SuggestionStatus::Conflict
            }
        } else {
            SuggestionStatus::New
        };

        env_var_suggestions.push(EnvVarSuggestionItem {
            key,
            value,
            status,
            supporting_report_count: report_count,
        });
    }

    catalog_suggestions.sort_by_key(|item| std::cmp::Reverse(item.supporting_report_count));
    env_var_suggestions.sort_by_key(|item| std::cmp::Reverse(item.supporting_report_count));
    launch_option_suggestions.sort_by_key(|item| std::cmp::Reverse(item.supporting_report_count));

    let is_stale = lookup.cache.as_ref().is_some_and(|c| c.is_stale);
    let tier = snapshot.tier.clone();
    let total_reports = snapshot.total_reports.unwrap_or(0);

    ProtonDbSuggestionSet {
        catalog_suggestions,
        env_var_suggestions,
        launch_option_suggestions,
        tier,
        total_reports,
        is_stale,
    }
}
