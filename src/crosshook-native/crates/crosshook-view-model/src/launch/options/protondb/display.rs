//! What the ProtonDB card shows, with Classic's text: the tier label and
//! tone, the summary items, the state label, the banner and the
//! "supporting reports" line.

use chrono::{DateTime, Utc};

use super::{CacheInfo, LookupResult, LookupState, Snapshot};

/// The card title.
pub const TITLE: &str = "ProtonDB Guidance";
/// The line under the title.
pub const SUBTITLE: &str = "Advisory Linux compatibility data for the current Steam App ID.";
/// The recommendations heading.
pub const COMMUNITY_TITLE: &str = "Community Recommendations";
/// Shown when the snapshot has no group.
pub const COMMUNITY_EMPTY: &str = "No community data available for this game yet.";
/// The smart suggestions heading.
pub const SMART_TITLE: &str = "Smart Suggestions";
/// The smart suggestions' stale banner.
pub const SMART_STALE: &str = "Suggestions are based on cached ProtonDB data and may be outdated.";
/// The overwrite confirmation heading.
pub const OVERWRITE_TITLE: &str = "Confirm conflicting environment-variable updates";
/// The overwrite confirmation help.
pub const OVERWRITE_COPY: &str =
    "Choose per key whether CrossHook should keep the current profile value or use the ProtonDB suggestion.";

/// Classic `formatTierLabel`: `_` and `-` split words, each capitalized.
#[must_use]
pub fn format_tier_label(tier: &str) -> String {
    tier.split(['_', '-'])
        .filter(|segment| !segment.is_empty())
        .map(|segment| {
            let mut chars = segment.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(chars).collect::<String>()
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The badge colour family of a tier (`tierClassName`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TierTone {
    /// `platinum`.
    Platinum,
    /// `gold`.
    Gold,
    /// `silver`.
    Silver,
    /// `bronze`.
    Bronze,
    /// `borked`.
    Borked,
    /// `native`.
    Native,
    /// Anything else.
    Unknown,
}

/// The tone of `tier`, case-insensitively.
#[must_use]
pub fn tier_tone(tier: &str) -> TierTone {
    match tier.to_lowercase().as_str() {
        "platinum" => TierTone::Platinum,
        "gold" => TierTone::Gold,
        "silver" => TierTone::Silver,
        "bronze" => TierTone::Bronze,
        "borked" => TierTone::Borked,
        "native" => TierTone::Native,
        _ => TierTone::Unknown,
    }
}

/// The header label without a snapshot (`STATE_LABELS`, "Ready").
#[must_use]
pub const fn state_label(state: LookupState) -> &'static str {
    match state {
        LookupState::Idle => "Awaiting Steam App ID",
        LookupState::Loading => "Loading ProtonDB",
        LookupState::Ready => "Ready",
        LookupState::Stale => "Cached result",
        LookupState::Unavailable => "Unavailable",
    }
}

/// Classic `formatRelativeTime` against `now`; "Invalid date" for a
/// timestamp it cannot read.
#[must_use]
pub fn format_relative_time(iso: &str, now: DateTime<Utc>) -> String {
    let Ok(then) = DateTime::parse_from_rfc3339(iso.trim()) else {
        return "Invalid date".to_owned();
    };
    let days = (now - then.with_timezone(&Utc)).num_milliseconds() / (1000 * 60 * 60 * 24);
    let plural = |n: i64, unit: &str| format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" });
    match days {
        i64::MIN..=0 => "today".to_owned(),
        1 => "yesterday".to_owned(),
        2..=6 => format!("{days} days ago"),
        7..=29 => plural(days / 7, "week"),
        _ => plural(days / 30, "month"),
    }
}

/// The badge next to the tier when the lookup shows cached data after a failed live lookup
/// (`LookupState::Stale`; core marks a lookup stale exactly then): `"Stale · <relative age>"`, or
/// `"Stale"` when no readable fetch time is known. `None` for any other state.
#[must_use]
pub fn stale_badge(lookup: &LookupResult, now: DateTime<Utc>) -> Option<String> {
    if lookup.state != LookupState::Stale {
        return None;
    }
    let cached = lookup.cache.as_ref().map(|cache| cache.fetched_at.as_str());
    let fetched = [
        cached,
        lookup.snapshot.as_ref().map(|s| s.fetched_at.as_str()),
    ]
    .into_iter()
    .flatten()
    .map(str::trim)
    .find(|at| DateTime::parse_from_rfc3339(at).is_ok());
    Some(match fetched {
        Some(at) => format!("Stale · {}", format_relative_time(at, now)),
        None => "Stale".to_owned(),
    })
}

/// One row of the summary list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetaItem {
    /// Label.
    pub label: &'static str,
    /// Value.
    pub value: String,
}

/// Classic's summary items, in order, the empty ones left out.
#[must_use]
pub fn meta_items(
    snapshot: &Snapshot,
    cache: Option<&CacheInfo>,
    trainer_version: Option<&str>,
    now: DateTime<Utc>,
) -> Vec<MetaItem> {
    let fetched = cache
        .map(|cache| cache.fetched_at.as_str())
        .filter(|at| !at.is_empty())
        .unwrap_or(snapshot.fetched_at.as_str());
    let freshness = (!fetched.is_empty()).then(|| format_relative_time(fetched, now));
    let items: [(&'static str, Option<String>); 8] = [
        ("Tier", Some(format_tier_label(&snapshot.tier))),
        ("Reports", snapshot.total_reports.map(|n| n.to_string())),
        ("Confidence", snapshot.confidence.clone()),
        ("Score", snapshot.score.map(|score| format!("{score:.2}"))),
        (
            "Best reported",
            snapshot
                .best_reported_tier
                .as_deref()
                .map(format_tier_label),
        ),
        (
            "Trending",
            snapshot.trending_tier.as_deref().map(format_tier_label),
        ),
        ("Trainer version", trainer_version.map(str::to_owned)),
        ("Last updated", freshness),
    ];
    items
        .into_iter()
        .filter_map(|(label, value)| value.map(|value| MetaItem { label, value }))
        .collect()
}

/// A banner under the summary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Banner {
    /// No Steam App ID.
    NoAppId,
    /// The first lookup runs.
    Loading,
    /// Cached data after a failed live lookup.
    Stale,
    /// ProtonDB cannot be reached.
    Unavailable,
    /// The data came from the cache.
    FromCache,
}

impl Banner {
    /// Classic's text.
    #[must_use]
    pub const fn text(self) -> &'static str {
        match self {
            Self::NoAppId => {
                "Add a Steam App ID to this profile to enable ProtonDB compatibility guidance."
            }
            Self::Loading => "Loading the latest ProtonDB tier and community recommendations.",
            Self::Stale => "Showing cached ProtonDB guidance because the live lookup failed.",
            Self::Unavailable => {
                "ProtonDB is unavailable right now. The rest of the profile editor remains fully usable."
            }
            Self::FromCache => "Loaded from the local metadata cache.",
        }
    }

    /// Whether it warns (stale or unavailable) rather than informs.
    #[must_use]
    pub const fn warns(self) -> bool {
        matches!(self, Self::Stale | Self::Unavailable)
    }
}

/// Classic `renderBanner`, without the version context the Environment tab
/// never passes.
#[must_use]
pub fn banner(
    has_app_id: bool,
    state: LookupState,
    has_snapshot: bool,
    cache: Option<&CacheInfo>,
) -> Option<Banner> {
    if !has_app_id {
        return Some(Banner::NoAppId);
    }
    match state {
        LookupState::Loading if !has_snapshot => Some(Banner::Loading),
        LookupState::Stale => Some(Banner::Stale),
        LookupState::Unavailable => Some(Banner::Unavailable),
        _ => cache
            .is_some_and(|cache| cache.from_cache)
            .then_some(Banner::FromCache),
    }
}

/// `"<source> • N supporting report(s)"`, as Classic writes it.
#[must_use]
pub fn supporting_text(source_label: &str, count: Option<u32>) -> String {
    match count {
        Some(n) => format!(
            "{source_label} • {n} supporting report{}",
            if n == 1 { "" } else { "s" }
        ),
        None => source_label.to_owned(),
    }
}
