use std::collections::{BTreeMap, HashMap};

use serde::Deserialize;

use super::models::{
    ProtonDbAdvisoryKind, ProtonDbAdvisoryNote, ProtonDbEnvVarSuggestion,
    ProtonDbLaunchOptionSuggestion, ProtonDbRecommendationGroup,
};

/// Environment keys a profile or suggestion may never set (compared after
/// trimming, case-insensitively).
pub const RESERVED_ENV_KEYS: &[&str] = &[
    "WINEPREFIX",
    "STEAM_COMPAT_DATA_PATH",
    "STEAM_COMPAT_CLIENT_INSTALL_PATH",
    "LD_PRELOAD",
    "LD_LIBRARY_PATH",
    "LD_AUDIT",
    "LD_DEBUG",
    "PATH",
    "HOME",
    "SHELL",
    "NODE_OPTIONS",
    "PYTHONPATH",
];
/// Key prefixes reserved the same way as [`RESERVED_ENV_KEYS`].
pub const BLOCKED_ENV_KEY_PREFIXES: &[&str] = &["STEAM_COMPAT_", "LD_"];
const MAX_ENV_GROUPS: usize = 3;
const MAX_LAUNCH_GROUPS: usize = 3;
const MAX_NOTE_GROUPS: usize = 4;
const MAX_GROUP_NOTES: usize = 3;

/// Whether an environment variable `key` is managed by CrossHook's launch
/// runtime and must not be overridden by a profile or a community
/// suggestion: once trimmed and uppercased, it is one of the reserved keys
/// (`RESERVED_ENV_KEYS`) or starts with one of the blocked prefixes
/// (`BLOCKED_ENV_KEY_PREFIXES`).
///
/// This is the one definition of "reserved". The ProtonDB report feed uses
/// it, and the Classic and native custom environment tables mirror it
/// (`customEnvVars.ts`, the view-model's `launch::options::environment`).
pub fn is_reserved_env_key(key: &str) -> bool {
    let normalized = key.trim().to_uppercase();
    RESERVED_ENV_KEYS.contains(&normalized.as_str())
        || BLOCKED_ENV_KEY_PREFIXES
            .iter()
            .any(|prefix| normalized.starts_with(prefix))
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct ProtonDbReportFeedResponse {
    #[serde(default)]
    pub reports: Vec<ProtonDbReportEntry>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct ProtonDbReportEntry {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub timestamp: i64,
    #[serde(default)]
    pub responses: ProtonDbReportResponses,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ProtonDbReportResponses {
    #[serde(default)]
    pub concluding_notes: String,
    #[serde(default)]
    pub launch_options: String,
    #[serde(default)]
    pub proton_version: String,
    #[serde(default)]
    pub variant: String,
    #[serde(default)]
    pub notes: ProtonDbReportNotes,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub(crate) struct ProtonDbReportNotes {
    #[serde(default)]
    pub variant: String,
}

#[derive(Default)]
struct EnvGroupAggregate {
    count: usize,
    env_vars: Vec<ProtonDbEnvVarSuggestion>,
    /// Per raw launch string: how many reports contributed that exact string (copy-only tails).
    launch_options: BTreeMap<String, usize>,
    notes: Vec<ProtonDbAdvisoryNote>,
}

#[derive(Default)]
struct LaunchGroupAggregate {
    count: usize,
    notes: Vec<ProtonDbAdvisoryNote>,
}

pub(crate) fn degraded_recommendation_group(message: &str) -> ProtonDbRecommendationGroup {
    ProtonDbRecommendationGroup {
        group_id: "report-feed-unavailable".to_string(),
        title: "Community recommendations unavailable".to_string(),
        summary: message.to_string(),
        ..ProtonDbRecommendationGroup::default()
    }
}

pub(crate) fn normalize_report_feed(
    feed: ProtonDbReportFeedResponse,
) -> Vec<ProtonDbRecommendationGroup> {
    let mut env_groups = BTreeMap::<String, EnvGroupAggregate>::new();
    let mut launch_groups = BTreeMap::<String, LaunchGroupAggregate>::new();
    let mut note_counts = BTreeMap::<String, usize>::new();

    for report in feed.reports {
        let source_label = source_label(&report);
        let note_text = normalize_text(&report.responses.concluding_notes);
        let raw_launch = normalize_text(&report.responses.launch_options);
        let env_vars = safe_env_var_suggestions(&raw_launch, &source_label);

        if !env_vars.is_empty() {
            let signature = env_group_signature(&env_vars);
            let entry = env_groups.entry(signature).or_default();
            entry.count += 1;
            if entry.env_vars.is_empty() {
                entry.env_vars = env_vars;
                for env_var in &mut entry.env_vars {
                    env_var.supporting_report_count = Some(entry.count as u32);
                }
            }
            if !raw_launch.is_empty() && launch_string_needs_copy_only(&raw_launch) {
                *entry.launch_options.entry(raw_launch.clone()).or_insert(0) += 1;
            }
            if !note_text.is_empty() {
                push_note(&mut entry.notes, &source_label, &note_text);
            }
            continue;
        }

        if !raw_launch.is_empty() {
            let entry = launch_groups.entry(raw_launch.clone()).or_default();
            entry.count += 1;
            if !note_text.is_empty() {
                push_note(&mut entry.notes, &source_label, &note_text);
            }
            continue;
        }

        if !note_text.is_empty() {
            *note_counts.entry(note_text).or_insert(0) += 1;
        }
    }

    let mut groups = Vec::new();

    let mut env_entries = env_groups.into_iter().collect::<Vec<_>>();
    env_entries.sort_by(|left, right| right.1.count.cmp(&left.1.count).then(left.0.cmp(&right.0)));
    for (index, (_, mut aggregate)) in env_entries.into_iter().take(MAX_ENV_GROUPS).enumerate() {
        for env_var in &mut aggregate.env_vars {
            env_var.supporting_report_count = Some(aggregate.count as u32);
        }

        groups.push(ProtonDbRecommendationGroup {
            group_id: format!("supported-env-{}", index + 1),
            title: "Suggested environment variables".to_string(),
            summary: format!(
                "Seen in {} ProtonDB report{}.",
                aggregate.count,
                if aggregate.count == 1 { "" } else { "s" }
            ),
            notes: aggregate.notes,
            env_vars: aggregate.env_vars,
            launch_options: aggregate
                .launch_options
                .into_iter()
                .map(|(text, count)| ProtonDbLaunchOptionSuggestion {
                    kind: ProtonDbAdvisoryKind::LaunchOption,
                    source_label: "Raw launch option".to_string(),
                    text,
                    supporting_report_count: Some(count as u32),
                })
                .collect(),
        });
    }

    let mut launch_entries = launch_groups.into_iter().collect::<Vec<_>>();
    launch_entries
        .sort_by(|left, right| right.1.count.cmp(&left.1.count).then(left.0.cmp(&right.0)));
    for (index, (launch, aggregate)) in launch_entries
        .into_iter()
        .take(MAX_LAUNCH_GROUPS)
        .enumerate()
    {
        groups.push(ProtonDbRecommendationGroup {
            group_id: format!("copy-only-launch-{}", index + 1),
            title: "Copy-only launch string".to_string(),
            summary: format!(
                "Seen in {} ProtonDB report{}.",
                aggregate.count,
                if aggregate.count == 1 { "" } else { "s" }
            ),
            notes: aggregate.notes,
            launch_options: vec![ProtonDbLaunchOptionSuggestion {
                kind: ProtonDbAdvisoryKind::LaunchOption,
                source_label: "Launch option".to_string(),
                text: launch,
                supporting_report_count: Some(aggregate.count as u32),
            }],
            ..ProtonDbRecommendationGroup::default()
        });
    }

    let mut notes = note_counts.into_iter().collect::<Vec<_>>();
    notes.sort_by(|left, right| right.1.cmp(&left.1).then(left.0.cmp(&right.0)));
    if !notes.is_empty() {
        groups.push(ProtonDbRecommendationGroup {
            group_id: "community-notes".to_string(),
            title: "Community notes".to_string(),
            summary: "Recent ProtonDB notes from community reports.".to_string(),
            notes: notes
                .into_iter()
                .take(MAX_NOTE_GROUPS)
                .map(|(text, count)| ProtonDbAdvisoryNote {
                    kind: ProtonDbAdvisoryKind::Note,
                    source_label: format!("{count} report{}", if count == 1 { "" } else { "s" }),
                    text,
                })
                .collect(),
            ..ProtonDbRecommendationGroup::default()
        });
    }

    groups
}

fn source_label(report: &ProtonDbReportEntry) -> String {
    let custom_variant = normalize_text(&report.responses.notes.variant);
    if !custom_variant.is_empty() {
        return format!("Custom Proton: {custom_variant}");
    }

    let variant = normalize_text(&report.responses.variant);
    if !variant.is_empty() && variant != "official" {
        return format!("Variant: {variant}");
    }

    let proton_version = normalize_text(&report.responses.proton_version);
    if !proton_version.is_empty() {
        return format!("Proton {proton_version}");
    }

    if !report.id.trim().is_empty() {
        return format!("Report {}", report.id.trim());
    }

    if report.timestamp > 0 {
        return format!("Report {}", report.timestamp);
    }

    "ProtonDB report".to_string()
}

fn push_note(notes: &mut Vec<ProtonDbAdvisoryNote>, source_label: &str, text: &str) {
    if notes.iter().any(|note| note.text == text) || notes.len() >= MAX_GROUP_NOTES {
        return;
    }

    notes.push(ProtonDbAdvisoryNote {
        kind: ProtonDbAdvisoryKind::Note,
        source_label: source_label.to_string(),
        text: text.to_string(),
    });
}

fn normalize_text(value: &str) -> String {
    value.trim().replace('\0', "")
}

fn env_group_signature(env_vars: &[ProtonDbEnvVarSuggestion]) -> String {
    env_vars
        .iter()
        .map(|env| format!("{}={}", env.key, env.value))
        .collect::<Vec<_>>()
        .join("\n")
}

fn safe_env_var_suggestions(raw_launch: &str, source_label: &str) -> Vec<ProtonDbEnvVarSuggestion> {
    let prefix = raw_launch
        .split("%command%")
        .next()
        .unwrap_or(raw_launch)
        .trim();
    if prefix.is_empty() {
        return Vec::new();
    }

    let mut env_map: HashMap<String, ProtonDbEnvVarSuggestion> = HashMap::new();
    for token in prefix.split_whitespace() {
        let Some((key, value)) = token.split_once('=') else {
            continue;
        };
        // `is_safe_env_key` already admits only trimmed ASCII-uppercase keys,
        // so `is_reserved_env_key` normalizes nothing further here.
        let normalized_key = key.trim();
        if !is_safe_env_key(normalized_key) || !is_safe_env_value(value) {
            continue;
        }
        if is_reserved_env_key(normalized_key) {
            continue;
        }
        env_map.insert(
            normalized_key.to_string(),
            ProtonDbEnvVarSuggestion {
                key: normalized_key.to_string(),
                value: value.to_string(),
                source_label: source_label.to_string(),
                supporting_report_count: None,
            },
        );
    }

    let mut env_vars: Vec<ProtonDbEnvVarSuggestion> = env_map.into_values().collect();
    env_vars.sort_by(|left, right| left.key.cmp(&right.key).then(left.value.cmp(&right.value)));
    env_vars
}

pub(crate) fn is_safe_env_key(key: &str) -> bool {
    let mut chars = key.chars();
    match chars.next() {
        Some(ch) if ch == '_' || ch.is_ascii_uppercase() => {}
        _ => return false,
    }

    chars.all(|ch| ch == '_' || ch.is_ascii_uppercase() || ch.is_ascii_digit())
}

pub(crate) fn is_safe_env_value(value: &str) -> bool {
    if value.contains('\0') {
        return false;
    }

    !value.chars().any(|ch| {
        ch.is_whitespace()
            || matches!(
                ch,
                '$' | ';' | '"' | '\'' | '\\' | '`' | '|' | '&' | '<' | '>' | '(' | ')' | '%'
            )
    })
}

fn launch_string_needs_copy_only(raw_launch: &str) -> bool {
    let prefix = raw_launch
        .split("%command%")
        .next()
        .unwrap_or(raw_launch)
        .trim();
    if prefix.is_empty() {
        return false;
    }

    prefix
        .split_whitespace()
        .any(|token| token.split_once('=').is_none() || token.contains('"') || token.contains('\''))
}

#[cfg(test)]
mod reserved_env_key_tests {
    use super::{is_reserved_env_key, BLOCKED_ENV_KEY_PREFIXES, RESERVED_ENV_KEYS};

    /// Mixed case: first letter upper, the rest lower (`Steam_Compat_Data_Path`).
    fn mixed(key: &str) -> String {
        let mut chars = key.chars();
        match (chars.next(), chars.as_str()) {
            (Some(first), rest) => format!(
                "{}{}",
                first.to_ascii_uppercase(),
                rest.to_ascii_lowercase()
            ),
            (None, _) => String::new(),
        }
    }

    #[test]
    fn every_reserved_key_is_reserved_in_any_case_or_padding() {
        for key in RESERVED_ENV_KEYS {
            assert!(is_reserved_env_key(key), "{key}");
            assert!(is_reserved_env_key(&key.to_ascii_lowercase()), "{key}");
            assert!(is_reserved_env_key(&mixed(key)), "{key}");
            assert!(
                is_reserved_env_key(&format!(" \t{} \n", mixed(key))),
                "{key}"
            );
        }
        for prefix in BLOCKED_ENV_KEY_PREFIXES {
            assert!(
                is_reserved_env_key(&format!("{prefix}ANYTHING")),
                "{prefix}"
            );
            assert!(
                is_reserved_env_key(&format!(" {}anything", prefix.to_ascii_lowercase())),
                "{prefix}"
            );
        }
    }

    #[test]
    fn near_misses_and_blank_keys_are_not_reserved() {
        for key in [
            "LD",
            "STEAM_COMPAT",
            "dxvk_hud",
            "PATH_SUFFIX",
            "DXVK_HUD",
            "WINEPREFIXES",
            "",
            "   ",
        ] {
            assert!(!is_reserved_env_key(key), "{key:?}");
        }
    }

    #[test]
    fn the_report_feed_drops_reserved_variables() {
        use super::{
            normalize_report_feed, ProtonDbReportEntry, ProtonDbReportFeedResponse,
            ProtonDbReportResponses,
        };
        let report = |launch_options: &str| ProtonDbReportEntry {
            id: String::new(),
            timestamp: 0,
            responses: ProtonDbReportResponses {
                launch_options: launch_options.to_string(),
                ..ProtonDbReportResponses::default()
            },
        };
        let groups = normalize_report_feed(ProtonDbReportFeedResponse {
            reports: vec![report(
                "WINEPREFIX=/p LD_PRELOAD=/x STEAM_COMPAT_APPID=1 DXVK_HUD=full %command%",
            )],
        });
        let keys: Vec<&str> = groups[0]
            .env_vars
            .iter()
            .map(|env| env.key.as_str())
            .collect();
        assert_eq!(keys, ["DXVK_HUD"], "only the unreserved variable survives");
    }
}
