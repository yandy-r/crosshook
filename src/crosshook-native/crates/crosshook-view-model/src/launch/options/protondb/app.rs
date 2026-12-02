//! Conversions from `crosshook-core`'s ProtonDB types (`app` feature only).

use crosshook_core::protondb as core;

use super::{
    CacheInfo, CatalogSuggestion, EnvSuggestion, EnvVarSuggestion, LaunchOptionText, LookupResult,
    LookupState, Note, RecommendationGroup, Snapshot, SuggestionSet, SuggestionStatus,
};

impl From<core::ProtonDbLookupState> for LookupState {
    fn from(state: core::ProtonDbLookupState) -> Self {
        match state {
            core::ProtonDbLookupState::Idle => Self::Idle,
            core::ProtonDbLookupState::Loading => Self::Loading,
            core::ProtonDbLookupState::Ready => Self::Ready,
            core::ProtonDbLookupState::Stale => Self::Stale,
            core::ProtonDbLookupState::Unavailable => Self::Unavailable,
        }
    }
}

impl From<core::ProtonDbRecommendationGroup> for RecommendationGroup {
    fn from(group: core::ProtonDbRecommendationGroup) -> Self {
        Self {
            group_id: group.group_id,
            title: group.title,
            summary: group.summary,
            notes: group
                .notes
                .into_iter()
                .map(|note| Note {
                    text: note.text,
                    source_label: note.source_label,
                })
                .collect(),
            env_vars: group
                .env_vars
                .into_iter()
                .map(|env| EnvSuggestion {
                    key: env.key,
                    value: env.value,
                    source_label: env.source_label,
                    supporting_report_count: env.supporting_report_count,
                })
                .collect(),
            launch_options: group
                .launch_options
                .into_iter()
                .map(|option| LaunchOptionText {
                    text: option.text,
                    source_label: option.source_label,
                    supporting_report_count: option.supporting_report_count,
                })
                .collect(),
        }
    }
}

impl From<core::ProtonDbSnapshot> for Snapshot {
    fn from(snapshot: core::ProtonDbSnapshot) -> Self {
        Self {
            tier: snapshot.tier.as_str().into_owned(),
            best_reported_tier: snapshot
                .best_reported_tier
                .map(|tier| tier.as_str().into_owned()),
            trending_tier: snapshot
                .trending_tier
                .map(|tier| tier.as_str().into_owned()),
            score: snapshot.score,
            confidence: snapshot.confidence,
            total_reports: snapshot.total_reports,
            groups: snapshot
                .recommendation_groups
                .into_iter()
                .map(Into::into)
                .collect(),
            source_url: snapshot.source_url,
            fetched_at: snapshot.fetched_at,
        }
    }
}

impl From<core::ProtonDbLookupResult> for LookupResult {
    fn from(result: core::ProtonDbLookupResult) -> Self {
        Self {
            state: result.state.into(),
            cache: result.cache.map(|cache| CacheInfo {
                fetched_at: cache.fetched_at,
                from_cache: cache.from_cache,
            }),
            snapshot: result.snapshot.map(Into::into),
        }
    }
}

impl From<core::SuggestionStatus> for SuggestionStatus {
    fn from(status: core::SuggestionStatus) -> Self {
        match status {
            core::SuggestionStatus::New => Self::New,
            core::SuggestionStatus::AlreadyApplied => Self::AlreadyApplied,
            core::SuggestionStatus::Conflict => Self::Conflict,
            core::SuggestionStatus::Dismissed => Self::Dismissed,
        }
    }
}

impl From<core::ProtonDbSuggestionSet> for SuggestionSet {
    fn from(set: core::ProtonDbSuggestionSet) -> Self {
        Self {
            catalog: set
                .catalog_suggestions
                .into_iter()
                .map(|item| CatalogSuggestion {
                    entry_id: item.catalog_entry_id,
                    label: item.label,
                    description: item.description,
                    status: item.status.into(),
                    supporting_report_count: item.supporting_report_count,
                })
                .collect(),
            env_vars: set
                .env_var_suggestions
                .into_iter()
                .map(|item| EnvVarSuggestion {
                    key: item.key,
                    value: item.value,
                    status: item.status.into(),
                    supporting_report_count: item.supporting_report_count,
                })
                .collect(),
            is_stale: set.is_stale,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lookup_result_converts_with_its_tiers_and_groups() {
        let result = core::ProtonDbLookupResult {
            app_id: "1".into(),
            state: core::ProtonDbLookupState::Stale,
            cache: Some(core::ProtonDbCacheState {
                fetched_at: "2026-12-01T00:00:00Z".into(),
                from_cache: true,
                ..Default::default()
            }),
            snapshot: Some(core::ProtonDbSnapshot {
                tier: core::ProtonDbTier::Gold,
                trending_tier: Some(core::ProtonDbTier::Other("odd-tier".into())),
                recommendation_groups: vec![core::ProtonDbRecommendationGroup {
                    title: "Fixes".into(),
                    env_vars: vec![core::ProtonDbEnvVarSuggestion {
                        key: "DXVK_ASYNC".into(),
                        value: "1".into(),
                        supporting_report_count: Some(3),
                        ..Default::default()
                    }],
                    ..Default::default()
                }],
                ..Default::default()
            }),
        };
        let converted = LookupResult::from(result);
        assert_eq!(converted.state, LookupState::Stale);
        assert!(converted
            .cache
            .as_ref()
            .is_some_and(|cache| cache.from_cache));
        let snapshot = converted.snapshot.expect("snapshot");
        assert_eq!(snapshot.tier, "gold");
        assert_eq!(snapshot.trending_tier.as_deref(), Some("odd-tier"));
        assert_eq!(snapshot.groups[0].env_vars[0].key, "DXVK_ASYNC");
        assert_eq!(
            snapshot.groups[0].env_vars[0].supporting_report_count,
            Some(3)
        );
    }

    #[test]
    fn a_suggestion_set_converts_with_its_statuses() {
        let set = core::ProtonDbSuggestionSet {
            env_var_suggestions: vec![core::EnvVarSuggestionItem {
                key: "A".into(),
                value: "1".into(),
                status: core::SuggestionStatus::Conflict,
                supporting_report_count: 2,
            }],
            is_stale: true,
            ..Default::default()
        };
        let converted = SuggestionSet::from(set);
        assert!(converted.is_stale);
        assert_eq!(converted.env_vars[0].status, SuggestionStatus::Conflict);
        assert!(converted.catalog.is_empty());
    }
}
