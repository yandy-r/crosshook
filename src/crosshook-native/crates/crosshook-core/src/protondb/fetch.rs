//! ProtonDB HTTP fetches: endpoints, the URL rule, capped JSON reads and the
//! report-feed hash.

use std::fmt;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use chrono::Utc;
use reqwest::{StatusCode, Url};
use serde::de::DeserializeOwned;
use serde::Deserialize;

use super::aggregation::{
    degraded_recommendation_group, normalize_report_feed, ProtonDbReportFeedResponse,
};
use super::models::{ProtonDbLookupResult, ProtonDbLookupState, ProtonDbSnapshot, ProtonDbTier};
use crate::net::{build_client, read_body_limited, send_checked, FetchError};

/// The only host the ProtonDB client requests, for the first request and for
/// every redirect target.
const PROTONDB_HOST: &str = "www.protondb.com";
const PROTONDB_ORIGIN: &str = "https://www.protondb.com";
/// Byte caps for each response body, read through a streamed limit.
pub(super) const SUMMARY_MAX_BYTES: usize = 64 * 1024;
pub(super) const COUNTS_MAX_BYTES: usize = 64 * 1024;
pub(super) const REPORT_FEED_MAX_BYTES: usize = 8 * 1024 * 1024;
const PAGE_SELECTOR_FIRST: i64 = 1;
const REQUEST_TIMEOUT_SECS: u64 = 6;
static PROTONDB_HTTP_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();

/// The ProtonDB URLs the client requests, all derived from one origin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtonDbEndpoints {
    app_page_base: String,
    counts: String,
    reports_base: String,
    summary_base: String,
}

impl ProtonDbEndpoints {
    /// Endpoints under `origin` (scheme, host and optional port, no path).
    ///
    /// Requests still pass the ProtonDB URL rule, so a non-ProtonDB origin is
    /// refused before any request and every live lookup fails; tests use
    /// that to force the stale-cache fallback.
    pub fn with_base(origin: &str) -> Self {
        let origin = origin.trim_end_matches('/');
        Self {
            app_page_base: format!("{origin}/app"),
            counts: format!("{origin}/data/counts.json"),
            reports_base: format!("{origin}/data/reports"),
            summary_base: format!("{origin}/api/v1/reports/summaries"),
        }
    }
}

impl Default for ProtonDbEndpoints {
    fn default() -> Self {
        Self::with_base(PROTONDB_ORIGIN)
    }
}

/// Returns true if `url` is `https` to [`PROTONDB_HOST`] on the default port
/// with no userinfo.
pub(super) fn is_protondb_url(url: &Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.host_str() == Some(PROTONDB_HOST)
}

#[derive(Debug)]
pub(super) enum ProtonDbError {
    NotFound,
    HashResolutionFailed,
    /// Built with its URL stripped.
    Network(reqwest::Error),
    InvalidAppId(String),
    InvalidTimestamp(i64),
    DisallowedUrl,
    TooLarge,
    Decode(serde_json::Error),
    ClientUnavailable,
}

/// A live lookup and whether its report-feed recommendations failed for a
/// reason that may clear on retry (as opposed to the game having no report
/// data on ProtonDB).
#[derive(Debug)]
pub(super) struct LiveLookup {
    pub(super) result: ProtonDbLookupResult,
    pub(super) recommendations_failed_transiently: bool,
}

impl From<FetchError> for ProtonDbError {
    fn from(error: FetchError) -> Self {
        match error {
            FetchError::DisallowedUrl => Self::DisallowedUrl,
            FetchError::TooLarge => Self::TooLarge,
            FetchError::Network(error) => Self::Network(error),
        }
    }
}

impl ProtonDbError {
    fn network(error: reqwest::Error) -> Self {
        Self::Network(error.without_url())
    }

    /// True unless the error means ProtonDB has no report feed for the game.
    fn is_transient_report_feed_failure(&self) -> bool {
        !matches!(self, Self::HashResolutionFailed | Self::InvalidAppId(_))
    }
}

impl fmt::Display for ProtonDbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => write!(f, "ProtonDB summary not found for this Steam App ID"),
            Self::HashResolutionFailed => {
                write!(f, "ProtonDB report feed hash could not be resolved")
            }
            Self::Network(error) => write!(f, "network error: {error}"),
            Self::InvalidAppId(id) => {
                write!(f, "app ID {id:?} cannot be used for a report feed lookup")
            }
            Self::InvalidTimestamp(ts) => {
                write!(f, "ProtonDB counts timestamp {ts} is not positive")
            }
            Self::DisallowedUrl => write!(f, "ProtonDB request URL is not allowed"),
            Self::TooLarge => write!(f, "ProtonDB response exceeds the size limit"),
            Self::Decode(error) => write!(f, "ProtonDB response is not valid JSON: {error}"),
            Self::ClientUnavailable => write!(f, "ProtonDB HTTP client is unavailable"),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProtonDbSummaryResponse {
    #[serde(default)]
    tier: ProtonDbTier,
    #[serde(default)]
    best_reported_tier: Option<ProtonDbTier>,
    #[serde(default)]
    trending_tier: Option<ProtonDbTier>,
    #[serde(default)]
    score: Option<f32>,
    #[serde(default)]
    confidence: Option<String>,
    #[serde(default, rename = "total")]
    total_reports: Option<u32>,
}

#[derive(Debug, Clone, Deserialize)]
struct ProtonDbCountsResponse {
    reports: i64,
    timestamp: i64,
}

/// A client and URL rule shared by every request of one lookup.
#[derive(Clone, Copy)]
struct Fetcher<'a> {
    client: &'a reqwest::Client,
    rule: &'a (dyn Fn(&Url) -> bool + Send + Sync),
}

impl Fetcher<'_> {
    /// Sends a checked GET; a 404 is returned as a response, not an error.
    async fn get(&self, url: &str) -> Result<reqwest::Response, ProtonDbError> {
        Ok(send_checked(self.client, url, self.rule).await?)
    }
}

/// Decodes a successful response's JSON body, read through `max_bytes`.
async fn read_json<T: DeserializeOwned>(
    response: reqwest::Response,
    max_bytes: usize,
) -> Result<T, ProtonDbError> {
    let response = response
        .error_for_status()
        .map_err(ProtonDbError::network)?;
    let body = read_body_limited(response, max_bytes).await?;
    serde_json::from_slice(&body).map_err(ProtonDbError::Decode)
}

pub(super) async fn fetch_live_lookup(
    client: Option<&reqwest::Client>,
    rule: &(dyn Fn(&Url) -> bool + Send + Sync),
    endpoints: &ProtonDbEndpoints,
    app_id: &str,
) -> Result<LiveLookup, ProtonDbError> {
    let client = client.ok_or(ProtonDbError::ClientUnavailable)?;
    let fetcher = Fetcher { client, rule };
    let summary_url = format!("{}/{app_id}.json", endpoints.summary_base);
    let summary = fetch_summary(fetcher, &summary_url).await?;
    let fetched_at = Utc::now().to_rfc3339();

    let mut snapshot = ProtonDbSnapshot {
        app_id: app_id.to_string(),
        tier: summary.tier,
        best_reported_tier: summary.best_reported_tier,
        trending_tier: summary.trending_tier,
        score: summary.score,
        confidence: summary.confidence,
        total_reports: summary.total_reports,
        source_url: format!("{}/{app_id}", endpoints.app_page_base),
        fetched_at,
        ..ProtonDbSnapshot::default()
    };

    let mut recommendations_failed_transiently = false;
    match fetch_recommendations(fetcher, endpoints, app_id).await {
        Ok(recommendation_groups) => {
            snapshot.recommendation_groups = recommendation_groups;
        }
        Err(error) => {
            tracing::warn!(app_id, %error, "ProtonDB report aggregation degraded");
            recommendations_failed_transiently = error.is_transient_report_feed_failure();
            let message = if recommendations_failed_transiently {
                "Community report data could not be loaded right now. Tier information is still shown above."
            } else {
                "No community report data is available for this game on ProtonDB yet."
            };
            snapshot.recommendation_groups = vec![degraded_recommendation_group(message)];
        }
    }

    Ok(LiveLookup {
        result: ProtonDbLookupResult {
            app_id: app_id.to_string(),
            state: ProtonDbLookupState::Ready,
            cache: None,
            snapshot: Some(snapshot),
        },
        recommendations_failed_transiently,
    })
}

pub(super) fn protondb_http_client() -> Result<&'static reqwest::Client, ProtonDbError> {
    if let Some(client) = PROTONDB_HTTP_CLIENT.get() {
        return Ok(client);
    }

    let client = build_client(
        Duration::from_secs(REQUEST_TIMEOUT_SECS),
        Arc::new(is_protondb_url),
    )
    .map_err(ProtonDbError::network)?;

    let _ = PROTONDB_HTTP_CLIENT.set(client);
    Ok(PROTONDB_HTTP_CLIENT
        .get()
        .expect("ProtonDB HTTP client should be initialized before use"))
}

async fn fetch_summary(
    fetcher: Fetcher<'_>,
    summary_url: &str,
) -> Result<ProtonDbSummaryResponse, ProtonDbError> {
    let response = fetcher.get(summary_url).await?;
    if response.status() == StatusCode::NOT_FOUND {
        return Err(ProtonDbError::NotFound);
    }
    read_json(response, SUMMARY_MAX_BYTES).await
}

async fn fetch_counts_json(
    fetcher: Fetcher<'_>,
    endpoints: &ProtonDbEndpoints,
) -> Result<ProtonDbCountsResponse, ProtonDbError> {
    let response = fetcher.get(&endpoints.counts).await?;
    let counts: ProtonDbCountsResponse = read_json(response, COUNTS_MAX_BYTES).await?;
    if counts.timestamp <= 0 {
        return Err(ProtonDbError::InvalidTimestamp(counts.timestamp));
    }
    Ok(counts)
}

fn report_feed_url(
    endpoints: &ProtonDbEndpoints,
    app_id: i64,
    counts: &ProtonDbCountsResponse,
) -> String {
    format!(
        "{}/all-devices/app/{}.json",
        endpoints.reports_base,
        report_feed_id(
            app_id,
            counts.reports,
            counts.timestamp,
            PAGE_SELECTOR_FIRST
        )
    )
}

async fn fetch_recommendations(
    fetcher: Fetcher<'_>,
    endpoints: &ProtonDbEndpoints,
    app_id: &str,
) -> Result<Vec<super::models::ProtonDbRecommendationGroup>, ProtonDbError> {
    let counts = fetch_counts_json(fetcher, endpoints).await?;

    // Defensive: `normalize_app_id` already limits ids to 12 ASCII digits,
    // which always parse.
    let app_id_i64 = app_id
        .parse::<i64>()
        .map_err(|_| ProtonDbError::InvalidAppId(app_id.to_string()))?;

    let mut response = fetcher
        .get(&report_feed_url(endpoints, app_id_i64, &counts))
        .await?;

    if response.status() == StatusCode::NOT_FOUND {
        let counts = fetch_counts_json(fetcher, endpoints).await?;
        response = fetcher
            .get(&report_feed_url(endpoints, app_id_i64, &counts))
            .await?;
    }

    if response.status() == StatusCode::NOT_FOUND {
        return Err(ProtonDbError::HashResolutionFailed);
    }

    let feed: ProtonDbReportFeedResponse = read_json(response, REPORT_FEED_MAX_BYTES).await?;
    Ok(normalize_report_feed(feed))
}

pub(super) fn report_feed_id(
    app_id: i64,
    reports_count: i64,
    counts_timestamp: i64,
    page_selector: i64,
) -> i64 {
    // ProtonDB's JS calls a 5-param hash function with only 4 args.
    // JS coerces the missing 5th arg to the literal string "undefined"
    // during concatenation — this is load-bearing for the hash output.
    hash_text(format!(
        "p{}*vRT{}undefined",
        compose_hash_part(app_id, reports_count, counts_timestamp),
        compose_hash_part(page_selector, app_id, counts_timestamp)
    ))
}

fn compose_hash_part(left: i64, right: i64, modulus: i64) -> String {
    // `right` and `modulus` come from the counts response; wrap instead of
    // panicking on a hostile payload (the hash already wraps at `i32`).
    format!("{right}p{}", left.wrapping_mul(right % modulus))
}

fn hash_text(value: String) -> i64 {
    value
        .chars()
        .chain(std::iter::once('m'))
        .fold(0_i32, |acc, ch| {
            acc.wrapping_mul(31).wrapping_add(ch as i32)
        })
        .unsigned_abs() as i64
}
