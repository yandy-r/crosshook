//! "Apply Suggested Env Vars": Classic `mergeProtonDbEnvVarGroup`,
//! `applyProtonDbGroupToProfile` and the status line of `useProtonDbApply`.

use super::super::EnvVarRecord;
use super::{CatalogEnvIndex, RecommendationGroup};

/// A suggested variable whose name the profile already uses with another value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvConflict {
    /// Name.
    pub key: String,
    /// The profile's value.
    pub current: String,
    /// ProtonDB's value.
    pub suggested: String,
}

/// The group's variables merged onto a record.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EnvMerge {
    /// The record after the merge.
    pub merged: EnvVarRecord,
    /// Variables with another value in the profile, not in `overwrite`.
    pub conflicts: Vec<EnvConflict>,
    /// Variables set (new, or overwritten).
    pub applied_keys: Vec<String>,
    /// Variables the profile already has with the same value.
    pub unchanged_keys: Vec<String>,
}

/// Classic `mergeProtonDbEnvVarGroup`: new variables are added, equal ones
/// left, others conflict unless named in `overwrite`.
#[must_use]
pub fn merge_env_group(
    current: &EnvVarRecord,
    group: &RecommendationGroup,
    overwrite: &[String],
) -> EnvMerge {
    let mut out = EnvMerge {
        merged: current.clone(),
        ..EnvMerge::default()
    };
    for env in &group.env_vars {
        match current.get(&env.key) {
            None => {
                out.merged.insert(env.key.clone(), env.value.clone());
                out.applied_keys.push(env.key.clone());
            }
            Some(existing) if *existing == env.value => out.unchanged_keys.push(env.key.clone()),
            Some(existing) if !overwrite.contains(&env.key) => out.conflicts.push(EnvConflict {
                key: env.key.clone(),
                current: existing.clone(),
                suggested: env.value.clone(),
            }),
            Some(_) => {
                out.merged.insert(env.key.clone(), env.value.clone());
                out.applied_keys.push(env.key.clone());
            }
        }
    }
    out
}

/// What applying a group does to the profile.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GroupApply {
    /// `launch.custom_env_vars` after the apply.
    pub env_vars: EnvVarRecord,
    /// Variables applied (raw or as an optimization).
    pub applied_keys: Vec<String>,
    /// Variables already set to the suggested value.
    pub unchanged_keys: Vec<String>,
    /// Optimizations to enable (not already enabled), in order.
    pub toggled_option_ids: Vec<String>,
    /// Applied variables that are an optimization catalog pair (they left
    /// the raw variables, whether or not their optimization was enabled).
    pub catalog_keys: Vec<String>,
}

/// Classic `applyProtonDbGroupToProfile`: the merge, then each applied
/// variable that is an optimization catalog pair leaves the raw variables
/// and enables that optimization instead.
#[must_use]
pub fn apply_group(
    current_env: &EnvVarRecord,
    enabled_option_ids: &[String],
    group: &RecommendationGroup,
    overwrite: &[String],
    catalog: &CatalogEnvIndex,
) -> GroupApply {
    let merge = merge_env_group(current_env, group, overwrite);
    let mut env_vars = merge.merged;
    let mut enabled: Vec<String> = enabled_option_ids.to_vec();
    let mut toggled_option_ids = Vec::new();
    let mut catalog_keys = Vec::new();
    for key in &merge.applied_keys {
        let Some(value) = env_vars.get(key).cloned() else {
            continue;
        };
        if let Some(entry) = catalog.entry_for(key, &value) {
            env_vars.remove(key);
            catalog_keys.push(key.clone());
            if !enabled.iter().any(|id| id == entry) {
                enabled.push(entry.to_owned());
                toggled_option_ids.push(entry.to_owned());
            }
        }
    }
    GroupApply {
        env_vars,
        applied_keys: merge.applied_keys,
        unchanged_keys: merge.unchanged_keys,
        toggled_option_ids,
        catalog_keys,
    }
}

/// The status line when nothing new was applied.
const ALREADY_MATCH: &str =
    "All suggested ProtonDB environment variables already match the current profile.";

/// The status line after an apply, as Classic words it.
#[must_use]
pub fn apply_status_message(apply: &GroupApply) -> String {
    let plural =
        |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    let applied = apply.applied_keys.len();
    let unchanged = apply.unchanged_keys.len();
    let toggled = apply.toggled_option_ids.len();
    if applied > 0 || toggled > 0 {
        let mut parts = Vec::new();
        if toggled > 0 {
            parts.push(plural(toggled, "optimization", "optimizations"));
        }
        // The raw variables only. Classic subtracts the toggled count, which
        // miscounts an already-enabled optimization or one enabled by two
        // variables.
        let env = applied.saturating_sub(apply.catalog_keys.len());
        if env > 0 {
            parts.push(plural(env, "env var", "env vars"));
        }
        // Only optimizations that were already enabled: nothing new.
        if parts.is_empty() {
            return ALREADY_MATCH.to_owned();
        }
        let left = if unchanged > 0 {
            format!(
                " and left {} unchanged",
                plural(unchanged, "existing match", "existing matches")
            )
        } else {
            String::new()
        };
        return format!("Applied {}{left}.", parts.join(" and "));
    }
    if unchanged > 0 {
        return ALREADY_MATCH.to_owned();
    }
    "No ProtonDB environment-variable changes were applied.".to_owned()
}
