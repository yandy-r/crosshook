use chrono::{DateTime, Duration as ChronoDuration, Utc};
use reqwest::Url;
use rusqlite::{params, OptionalExtension};

use super::fetch::{
    fetch_live_lookup, is_protondb_url, protondb_http_client, LiveLookup, ProtonDbEndpoints,
};
use super::models::{
    cache_key_for_app_id, normalize_app_id, ProtonDbCacheState, ProtonDbLookupResult,
    ProtonDbLookupState,
};
use crate::metadata::{MetadataStore, MetadataStoreError};

const CACHE_TTL_HOURS: i64 = 6;
/// Lifetime of a snapshot whose report-feed recommendations failed for a
/// reason that may clear on retry: long enough to avoid hammering ProtonDB,
/// short enough that suggestions come back soon after the network recovers.
const TRANSIENT_FAILURE_TTL_MINUTES: i64 = 10;

#[derive(Debug, Clone)]
struct CachedLookupRow {
    payload_json: String,
    fetched_at: String,
    expires_at: Option<String>,
}

/// Looks up ProtonDB data for a Steam app id against `endpoints` (still under
/// the ProtonDB URL rule), using a six-hour cache with a stale fallback when
/// the live lookup fails.
///
/// When only the report-feed recommendations fail for a reason that may
/// clear on retry, the result is returned but never replaces an existing
/// cache row (so a good snapshot survives); with no row yet it is cached for
/// [`TRANSIENT_FAILURE_TTL_MINUTES`] only.
///
/// `app_id` must be a bounded positive ASCII decimal
/// ([`normalize_app_id`]); anything else returns the default result before
/// any URL or cache key is built.
pub async fn lookup_protondb_with_endpoints(
    metadata_store: &MetadataStore,
    app_id: &str,
    force_refresh: bool,
    endpoints: &ProtonDbEndpoints,
) -> ProtonDbLookupResult {
    // A client that cannot be built fails the live lookup, so the stale
    // cache still answers.
    let client = protondb_http_client()
        .inspect_err(|error| tracing::warn!(%error, "ProtonDB HTTP client unavailable"))
        .ok();
    lookup_protondb_with(
        metadata_store,
        app_id,
        force_refresh,
        endpoints,
        client,
        &is_protondb_url,
    )
    .await
}

/// [`lookup_protondb_with_endpoints`] with an explicit client and URL rule. The client must
/// have been built with the same rule.
pub(super) async fn lookup_protondb_with(
    metadata_store: &MetadataStore,
    app_id: &str,
    force_refresh: bool,
    endpoints: &ProtonDbEndpoints,
    client: Option<&reqwest::Client>,
    rule: &(dyn Fn(&Url) -> bool + Send + Sync),
) -> ProtonDbLookupResult {
    let Some(app_id) = normalize_app_id(app_id) else {
        return ProtonDbLookupResult::default();
    };

    let cache_key = cache_key_for_app_id(&app_id);
    if !force_refresh {
        if let Some(valid_cache) = load_cached_lookup_row(metadata_store, &cache_key, false) {
            if let Some(result) = cached_result_from_row(&app_id, &cache_key, valid_cache, false) {
                return result;
            }
        }
    }

    match fetch_live_lookup(client, rule, endpoints, &app_id).await {
        Ok(LiveLookup {
            mut result,
            recommendations_failed_transiently: false,
        }) => {
            attach_cache_state(&mut result, &cache_key, cache_ttl());
            persist_lookup_result(metadata_store, &cache_key, &result);
            result
        }
        Ok(LiveLookup {
            mut result,
            recommendations_failed_transiently: true,
        }) => {
            attach_cache_state(&mut result, &cache_key, transient_failure_ttl());
            if load_cached_lookup_row(metadata_store, &cache_key, true).is_none() {
                persist_lookup_result(metadata_store, &cache_key, &result);
            }
            result
        }
        Err(error) => {
            tracing::warn!(app_id, %error, "ProtonDB live lookup failed");
            if let Some(stale_cache) = load_cached_lookup_row(metadata_store, &cache_key, true) {
                if let Some(result) = cached_result_from_row(&app_id, &cache_key, stale_cache, true)
                {
                    return result;
                }
            }

            ProtonDbLookupResult {
                app_id,
                state: ProtonDbLookupState::Unavailable,
                cache: Some(ProtonDbCacheState {
                    cache_key,
                    is_offline: true,
                    ..ProtonDbCacheState::default()
                }),
                snapshot: None,
            }
        }
    }
}

fn cache_ttl() -> ChronoDuration {
    ChronoDuration::hours(CACHE_TTL_HOURS)
}

fn transient_failure_ttl() -> ChronoDuration {
    ChronoDuration::minutes(TRANSIENT_FAILURE_TTL_MINUTES)
}

/// Attaches the cache state of a freshly fetched result that expires `ttl`
/// after its fetch.
fn attach_cache_state(result: &mut ProtonDbLookupResult, cache_key: &str, ttl: ChronoDuration) {
    let fetched_at = result
        .snapshot
        .as_ref()
        .map(|snapshot| snapshot.fetched_at.clone())
        .unwrap_or_default();
    let expires_at = parse_rfc3339(&fetched_at).map(|time| (time + ttl).to_rfc3339());

    result.cache = Some(ProtonDbCacheState {
        cache_key: cache_key.to_string(),
        fetched_at,
        expires_at,
        from_cache: false,
        is_stale: false,
        is_offline: false,
    });
}

fn persist_lookup_result(
    metadata_store: &MetadataStore,
    cache_key: &str,
    result: &ProtonDbLookupResult,
) {
    let Some(cache) = result.cache.as_ref() else {
        return;
    };

    let Ok(payload) = serde_json::to_string(result) else {
        tracing::warn!(cache_key, "failed to serialize ProtonDB cache payload");
        return;
    };

    if let Err(error) = metadata_store.put_cache_entry(
        result
            .snapshot
            .as_ref()
            .map(|snapshot| snapshot.source_url.as_str())
            .unwrap_or_default(),
        cache_key,
        &payload,
        cache.expires_at.as_deref(),
    ) {
        tracing::warn!(cache_key, %error, "failed to persist ProtonDB cache payload");
    }
}

fn load_cached_lookup_row(
    metadata_store: &MetadataStore,
    cache_key: &str,
    allow_expired: bool,
) -> Option<CachedLookupRow> {
    if !metadata_store.is_available() {
        return None;
    }

    let now = Utc::now().to_rfc3339();
    let action = if allow_expired {
        "load a cached ProtonDB row"
    } else {
        "load a valid cached ProtonDB row"
    };

    metadata_store
        .with_sqlite_conn(action, |conn| {
            let sql = if allow_expired {
                "SELECT payload_json, fetched_at, expires_at \
                 FROM external_cache_entries WHERE cache_key = ?1 LIMIT 1"
            } else {
                "SELECT payload_json, fetched_at, expires_at \
                 FROM external_cache_entries \
                 WHERE cache_key = ?1 AND (expires_at IS NULL OR expires_at > ?2) LIMIT 1"
            };

            let row_params = if allow_expired {
                params![cache_key]
            } else {
                params![cache_key, now]
            };

            conn.query_row(sql, row_params, |row| {
                Ok(CachedLookupRow {
                    payload_json: row.get::<_, Option<String>>(0)?.unwrap_or_default(),
                    fetched_at: row.get::<_, String>(1)?,
                    expires_at: row.get::<_, Option<String>>(2)?,
                })
            })
            .optional()
            .map_err(|source| MetadataStoreError::Database {
                action: "query a ProtonDB cache row",
                source,
            })
        })
        .ok()
        .flatten()
}

fn cached_result_from_row(
    app_id: &str,
    cache_key: &str,
    row: CachedLookupRow,
    is_stale: bool,
) -> Option<ProtonDbLookupResult> {
    if row.payload_json.trim().is_empty() {
        return None;
    }

    let mut result = serde_json::from_str::<ProtonDbLookupResult>(&row.payload_json).ok()?;
    result.snapshot.as_ref()?;

    result.app_id = app_id.to_string();
    result.state = if is_stale {
        ProtonDbLookupState::Stale
    } else {
        ProtonDbLookupState::Ready
    };
    result.cache = Some(ProtonDbCacheState {
        cache_key: cache_key.to_string(),
        fetched_at: row.fetched_at.clone(),
        expires_at: row.expires_at.clone(),
        from_cache: true,
        is_stale,
        is_offline: is_stale,
    });

    if let Some(snapshot) = result.snapshot.as_mut() {
        if snapshot.app_id.trim().is_empty() {
            snapshot.app_id = app_id.to_string();
        }
        if snapshot.fetched_at.trim().is_empty() {
            snapshot.fetched_at = row.fetched_at;
        }
    }

    Some(result)
}

fn parse_rfc3339(value: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(value)
        .ok()
        .map(|time| time.with_timezone(&Utc))
}
