use chrono::{DateTime, Utc};

use super::*;
use crate::launch::options::EnvVarRecord;

pub(super) fn record(pairs: &[(&str, &str)]) -> EnvVarRecord {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}

pub(super) fn env(key: &str, value: &str) -> EnvSuggestion {
    EnvSuggestion {
        key: key.into(),
        value: value.into(),
        source_label: "Reports".into(),
        supporting_report_count: Some(2),
    }
}

pub(super) fn group(id: &str, vars: &[(&str, &str)]) -> RecommendationGroup {
    RecommendationGroup {
        group_id: id.into(),
        title: format!("Group {id}"),
        env_vars: vars.iter().map(|(k, v)| env(k, v)).collect(),
        ..RecommendationGroup::default()
    }
}

fn now() -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-12-02T12:00:00Z")
        .expect("now")
        .with_timezone(&Utc)
}

#[test]
fn tier_labels_and_tones_follow_classic() {
    assert_eq!(format_tier_label("gold"), "Gold");
    assert_eq!(
        format_tier_label("pending_review-tier"),
        "Pending Review Tier"
    );
    assert_eq!(format_tier_label("__"), "");
    assert_eq!(tier_tone("Platinum"), TierTone::Platinum);
    assert_eq!(tier_tone("experimental"), TierTone::Unknown);
    assert_eq!(state_label(LookupState::Idle), "Awaiting Steam App ID");
    assert_eq!(state_label(LookupState::Stale), "Cached result");
}

#[test]
fn relative_time_buckets_match_classic() {
    let cases = [
        ("2026-12-02T08:00:00Z", "today"),
        ("2026-12-03T08:00:00Z", "today"),
        ("2026-12-01T11:00:00Z", "yesterday"),
        ("2026-11-28T12:00:00Z", "4 days ago"),
        ("2026-11-25T12:00:00Z", "1 week ago"),
        ("2026-11-10T12:00:00Z", "3 weeks ago"),
        ("2026-10-31T12:00:00Z", "1 month ago"),
        ("2026-06-01T12:00:00Z", "6 months ago"),
        ("not a date", "Invalid date"),
    ];
    for (iso, expected) in cases {
        assert_eq!(format_relative_time(iso, now()), expected, "{iso}");
    }
}

#[test]
fn meta_items_keep_classics_order_and_skip_empty_values() {
    let snapshot = Snapshot {
        tier: "gold".into(),
        total_reports: Some(12),
        score: Some(0.8),
        trending_tier: Some("platinum".into()),
        fetched_at: "2026-12-01T11:00:00Z".into(),
        ..Snapshot::default()
    };
    let items: Vec<(&str, String)> = meta_items(&snapshot, None, Some("1.2"), now())
        .into_iter()
        .map(|item| (item.label, item.value))
        .collect();
    assert_eq!(
        items,
        [
            ("Tier", "Gold".to_owned()),
            ("Reports", "12".to_owned()),
            ("Score", "0.80".to_owned()),
            ("Trending", "Platinum".to_owned()),
            ("Trainer version", "1.2".to_owned()),
            ("Last updated", "yesterday".to_owned()),
        ]
    );
    // The cache's fetch time wins over the snapshot's.
    let cache = CacheInfo {
        fetched_at: "2026-11-28T12:00:00Z".into(),
        from_cache: true,
    };
    let last = meta_items(&snapshot, Some(&cache), None, now())
        .pop()
        .expect("item");
    assert_eq!(last.value, "4 days ago");
}

#[test]
fn the_stale_badge_names_the_age_of_cached_data_only_for_a_stale_lookup() {
    let lookup = |state, cache_at: Option<&str>, snapshot_at: &str| LookupResult {
        state,
        cache: cache_at.map(|at| CacheInfo {
            fetched_at: at.into(),
            from_cache: true,
        }),
        snapshot: Some(Snapshot {
            fetched_at: snapshot_at.into(),
            ..Snapshot::default()
        }),
    };
    // The cache's fetch time wins; the snapshot's is the fallback.
    assert_eq!(
        stale_badge(
            &lookup(LookupState::Stale, Some("2026-11-28T12:00:00Z"), ""),
            now()
        )
        .as_deref(),
        Some("Stale · 4 days ago")
    );
    assert_eq!(
        stale_badge(
            &lookup(LookupState::Stale, None, "2026-11-10T12:00:00Z"),
            now()
        )
        .as_deref(),
        Some("Stale · 3 weeks ago")
    );
    // No readable time: the badge still says it is stale.
    for (cache, snapshot) in [(None, ""), (Some("not a date"), "also not")] {
        assert_eq!(
            stale_badge(&lookup(LookupState::Stale, cache, snapshot), now()).as_deref(),
            Some("Stale")
        );
    }
    // Fresh, loading, unavailable and idle lookups show no badge, cached or not.
    for state in [
        LookupState::Ready,
        LookupState::Loading,
        LookupState::Unavailable,
        LookupState::Idle,
    ] {
        assert_eq!(
            stale_badge(
                &lookup(state, Some("2026-11-28T12:00:00Z"), "2026-11-28T12:00:00Z"),
                now()
            ),
            None,
            "{state:?}"
        );
    }
}

#[test]
fn banners_follow_classics_order() {
    let cache = CacheInfo {
        fetched_at: String::new(),
        from_cache: true,
    };
    assert_eq!(
        banner(false, LookupState::Ready, true, Some(&cache)),
        Some(Banner::NoAppId)
    );
    assert_eq!(
        banner(true, LookupState::Loading, false, None),
        Some(Banner::Loading)
    );
    assert_eq!(banner(true, LookupState::Loading, true, None), None);
    assert_eq!(
        banner(true, LookupState::Stale, true, Some(&cache)),
        Some(Banner::Stale)
    );
    assert_eq!(
        banner(true, LookupState::Unavailable, false, None),
        Some(Banner::Unavailable)
    );
    assert_eq!(
        banner(true, LookupState::Ready, true, Some(&cache)),
        Some(Banner::FromCache)
    );
    assert_eq!(banner(true, LookupState::Ready, true, None), None);
    assert!(Banner::Stale.warns() && !Banner::FromCache.warns());
}

#[test]
fn supporting_text_and_group_keys_read_as_classic() {
    assert_eq!(
        supporting_text("Reports", Some(1)),
        "Reports • 1 supporting report"
    );
    assert_eq!(
        supporting_text("Reports", Some(3)),
        "Reports • 3 supporting reports"
    );
    assert_eq!(supporting_text("Reports", None), "Reports");
    assert_eq!(group(" id ", &[]).key(0), "id");
    let mut untitled = group("", &[]);
    untitled.title = "  ".into();
    assert_eq!(untitled.key(4), "group-4");
}

#[test]
fn the_merge_adds_keeps_and_conflicts_as_classic() {
    let current = record(&[("SAME", "1"), ("DIFF", "old")]);
    let group = group("g", &[("NEW", "x"), ("SAME", "1"), ("DIFF", "new")]);
    let merge = merge_env_group(&current, &group, &[]);
    assert_eq!(merge.applied_keys, ["NEW"]);
    assert_eq!(merge.unchanged_keys, ["SAME"]);
    assert_eq!(
        merge.conflicts,
        [EnvConflict {
            key: "DIFF".into(),
            current: "old".into(),
            suggested: "new".into(),
        }]
    );
    assert_eq!(merge.merged.get("DIFF").map(String::as_str), Some("old"));
    let overwrite = merge_env_group(&current, &group, &["DIFF".to_owned()]);
    assert_eq!(overwrite.applied_keys, ["NEW", "DIFF"]);
    assert_eq!(
        overwrite.merged.get("DIFF").map(String::as_str),
        Some("new")
    );
}

#[test]
fn a_catalog_pair_enables_its_optimization_instead_of_a_raw_variable() {
    let catalog = CatalogEnvIndex::new([(
        "use_dxvk_async".to_owned(),
        vec![("DXVK_ASYNC".to_owned(), "1".to_owned())],
    )]);
    let group = group("g", &[("DXVK_ASYNC", "1"), ("PROTON_LOG", "1")]);
    let apply = apply_group(&record(&[]), &[], &group, &[], &catalog);
    assert_eq!(apply.env_vars, record(&[("PROTON_LOG", "1")]));
    assert_eq!(apply.toggled_option_ids, ["use_dxvk_async"]);
    assert_eq!(
        apply_status_message(&apply),
        "Applied 1 optimization and 1 env var."
    );
    // Already enabled: removed from the raw variables, not toggled again.
    let again = apply_group(
        &record(&[]),
        &["use_dxvk_async".to_owned()],
        &group,
        &[],
        &catalog,
    );
    assert!(again.toggled_option_ids.is_empty());
    assert!(!again.env_vars.contains_key("DXVK_ASYNC"));
    assert_eq!(
        apply_status_message(&again),
        "Applied 1 env var.",
        "an already-enabled optimization is not counted as a raw variable"
    );
    let only_enabled = apply_group(
        &record(&[]),
        &["use_dxvk_async".to_owned()],
        &RecommendationGroup {
            env_vars: vec![env("DXVK_ASYNC", "1")],
            ..group.clone()
        },
        &[],
        &catalog,
    );
    assert_eq!(
        apply_status_message(&only_enabled),
        "All suggested ProtonDB environment variables already match the current profile."
    );
}

#[test]
fn status_messages_match_classic() {
    let with = |applied: &[&str], unchanged: &[&str], toggled: &[&str]| GroupApply {
        env_vars: record(&[]),
        applied_keys: applied.iter().map(|k| (*k).to_owned()).collect(),
        unchanged_keys: unchanged.iter().map(|k| (*k).to_owned()).collect(),
        toggled_option_ids: toggled.iter().map(|k| (*k).to_owned()).collect(),
        catalog_keys: applied
            .iter()
            .take(toggled.len())
            .map(|k| (*k).to_owned())
            .collect(),
    };
    assert_eq!(
        apply_status_message(&with(&["A", "B"], &["C"], &[])),
        "Applied 2 env vars and left 1 existing match unchanged."
    );
    assert_eq!(
        apply_status_message(&with(&["A"], &["C", "D"], &["opt"])),
        "Applied 1 optimization and left 2 existing matches unchanged."
    );
    assert_eq!(
        apply_status_message(&with(&[], &["C"], &[])),
        "All suggested ProtonDB environment variables already match the current profile."
    );
    assert_eq!(
        apply_status_message(&with(&[], &[], &[])),
        "No ProtonDB environment-variable changes were applied."
    );
}
