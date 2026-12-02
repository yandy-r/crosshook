//! Readiness data as plain owned values, and the selectors the review step
//! and the host tools list read.
//!
//! The types mirror what the UI needs of `crosshook_core::onboarding`
//! (`ReadinessCheckResult`, `HealthIssue`, `HostToolCheckResult`, ...) and
//! of the cached host snapshot; the bridge converts into them. Selectors are
//! ports of Classic `checkBadges.ts`, `ReadinessChecklist.tsx` (category
//! order and labels, tool state) and `WizardReviewSummary.tsx` (summary
//! sentence and pre-run hint). Runtime-only.

/// How serious a readiness check row is (`HealthIssueSeverity`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CheckSeverity {
    /// A failed check.
    Error,
    /// A check that passed with a caveat.
    Warning,
    /// Information only.
    Info,
}

/// The colour role of a badge; the theme maps it to a token.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BadgeTone {
    /// `--crosshook-color-danger`.
    Danger,
    /// `--crosshook-color-warning`.
    Warning,
    /// `--crosshook-color-info`.
    Info,
    /// `--crosshook-color-success`.
    Success,
}

/// `✓`: a passed or found item.
pub(super) const GLYPH_CHECK: &str = "\u{2713}";
/// `✗`: a failed or missing item.
pub(super) const GLYPH_CROSS: &str = "\u{2717}";
/// `⚠`: a warning or an optional missing tool.
const GLYPH_WARNING: &str = "\u{26A0}";

/// The glyph and colour role of a check row (Classic `resolveCheckIcon` and
/// `resolveCheckColor`): `✗` danger, `⚠` warning, `ℹ` info.
pub fn severity_badge(severity: CheckSeverity) -> (&'static str, BadgeTone) {
    match severity {
        CheckSeverity::Error => (GLYPH_CROSS, BadgeTone::Danger),
        CheckSeverity::Warning => (GLYPH_WARNING, BadgeTone::Warning),
        CheckSeverity::Info => ("\u{2139}", BadgeTone::Info),
    }
}

/// One system check row (`HealthIssue`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadinessCheck {
    /// The profile or environment field the check is about.
    pub field: String,
    /// The path it inspected, if any.
    pub path: String,
    /// The row text.
    pub message: String,
    /// Severity.
    pub severity: CheckSeverity,
    /// What to do about it; `None` when the backend gave none.
    pub remediation: Option<String>,
}

/// One host tool row (`HostToolCheckResult` and its install hint).
///
/// The text fields come from the readiness catalog, which a user override
/// file can replace, so they are untrusted. Views must render them through
/// `crosshook_widgets::text::one_line` or `visible`, and offer a copy action
/// only when that sanitizing left the text unchanged. The bridge conversion
/// already keeps only an `https://` `docs_url` and drops an install command
/// or alternatives text that holds a control character.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostToolRow {
    /// Stable tool id (`gamescope`, `umu_run`, ...).
    pub tool_id: String,
    /// Display name.
    pub display_name: String,
    /// Category key (`runtime`, `performance`, ...); may be empty.
    pub category: String,
    /// The probe found the tool.
    pub is_available: bool,
    /// The tool is required rather than optional.
    pub is_required: bool,
    /// Distro family the install hint is for, when there is one.
    pub install_distro_family: Option<String>,
    /// Command that installs the tool; never holds a control character.
    pub install_command: Option<String>,
    /// Other ways to get the tool; never holds a control character.
    pub alternatives: Option<String>,
    /// Upstream documentation; always an `https://` URL.
    pub docs_url: Option<String>,
}

/// Guidance for installing umu-launcher on the host (`UmuInstallGuidance`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UmuGuidance {
    /// Host shell command to run; `None` when the catalog's command was
    /// dropped as unsafe (see [`HostToolRow`]).
    pub install_command: Option<String>,
    /// Official documentation; `None` unless the catalog gave an `https://`
    /// URL.
    pub docs_url: Option<String>,
    /// Row description.
    pub description: String,
}

/// Steam Deck caveats (`SteamDeckCaveats`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeckCaveats {
    /// Summary.
    pub description: String,
    /// One bullet per caveat.
    pub items: Vec<String>,
    /// Documentation; `None` unless the catalog gave an `https://` URL.
    pub docs_url: Option<String>,
}

/// The result of one readiness probe, or the cached last one.
///
/// A cached snapshot carries no `checks`, `umu_guidance` or `deck_caveats`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReadinessSnapshot {
    /// System check rows.
    pub checks: Vec<ReadinessCheck>,
    /// Host tool rows.
    pub tools: Vec<HostToolRow>,
    /// Detected host distro family (`Arch`, `SteamOS`, ...); may be empty.
    pub detected_distro_family: String,
    /// Every check passed.
    pub all_passed: bool,
    /// Number of failed checks; the summary sentence counts these.
    pub critical_failures: usize,
    /// Number of warnings.
    pub warnings: usize,
    /// umu-launcher install guidance, if the backend offers it.
    pub umu_guidance: Option<UmuGuidance>,
    /// Steam Deck caveats, if the host is a Deck.
    pub deck_caveats: Option<DeckCaveats>,
    /// When the probe ran, as a display label.
    pub checked_at: Option<String>,
}

/// The sentence under System Checks once a result exists.
pub fn summary_line(snapshot: &ReadinessSnapshot) -> String {
    if snapshot.critical_failures == 0 {
        "All checks passed.".to_owned()
    } else {
        format!("{} issue(s) found.", snapshot.critical_failures)
    }
}

/// The text under System Checks before any result exists (Classic renders
/// `Run Checks` in bold inside it).
pub const RUN_CHECKS_HINT: &str = "Click Run Checks to verify your environment before saving.";

/// The Run Checks button label.
pub fn run_checks_label(running: bool) -> &'static str {
    if running {
        "Running Checks..."
    } else {
        "Run Checks"
    }
}

/// The footer text after a probe: `Last checked at {checked_at}`.
pub fn last_checked_text(checked_at: &str) -> String {
    format!("Last checked at {checked_at}")
}

/// A host tool row's state badge (Classic `HostToolsReadinessSection`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ToolBadge {
    /// Available.
    Ok,
    /// Required and missing.
    Missing,
    /// Optional and missing.
    Optional,
}

impl ToolBadge {
    /// The badge text.
    pub fn label(self) -> &'static str {
        match self {
            Self::Ok => "OK",
            Self::Missing => "Missing",
            Self::Optional => "Optional",
        }
    }

    /// The badge glyph: `✓` found, `✕` missing, `⚠` optional.
    pub fn glyph(self) -> &'static str {
        match self {
            Self::Ok => GLYPH_CHECK,
            Self::Missing => "\u{2715}",
            Self::Optional => GLYPH_WARNING,
        }
    }

    /// The badge colour role.
    pub fn tone(self) -> BadgeTone {
        match self {
            Self::Ok => BadgeTone::Success,
            Self::Missing => BadgeTone::Danger,
            Self::Optional => BadgeTone::Warning,
        }
    }
}

/// The state badge of `tool`.
pub fn tool_badge(tool: &HostToolRow) -> ToolBadge {
    match (tool.is_available, tool.is_required) {
        (true, _) => ToolBadge::Ok,
        (false, true) => ToolBadge::Missing,
        (false, false) => ToolBadge::Optional,
    }
}

/// Whether `tool` has an Install help toggle: a non-blank docs URL, install
/// command or alternatives text.
pub fn has_install_help(tool: &HostToolRow) -> bool {
    [&tool.docs_url, &tool.install_command, &tool.alternatives]
        .into_iter()
        .any(|value| value.as_deref().is_some_and(|text| !text.trim().is_empty()))
}

/// Category keys shown first, in this order.
const CATEGORY_ORDER: [&str; 5] = [
    "runtime",
    "performance",
    "overlay",
    "compatibility",
    "prefix_tools",
];

/// A category's heading. Known keys have fixed labels; any other key shows
/// as given (Classic shows an unknown category lowercased, and the `other`
/// bucket for a blank category as `other`).
///
/// The empty arm only serves direct callers: [`group_tools`] already maps a
/// blank category to the key `other` (as Classic does), so its groups never
/// pass an empty key here.
pub fn category_label(category: &str) -> String {
    match category.trim().to_lowercase().as_str() {
        "runtime" => "Runtime".to_owned(),
        "performance" => "Performance".to_owned(),
        "overlay" => "Overlay".to_owned(),
        "compatibility" => "Compatibility".to_owned(),
        "prefix_tools" => "Prefix tools".to_owned(),
        _ if category.is_empty() => "Other".to_owned(),
        _ => category.to_owned(),
    }
}

/// One category of host tools.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolGroup<'a> {
    /// Lowercased category key (`other` for a blank one).
    pub key: String,
    /// Heading ([`category_label`] of the key).
    pub label: String,
    /// The category's tools, in the backend's order (Classic does not sort
    /// within a category).
    pub tools: Vec<&'a HostToolRow>,
}

/// Groups `tools` by category (Classic `groupHostToolsByCategory`): runtime,
/// performance, overlay, compatibility and prefix tools first in that order,
/// then every other category sorted by key (case-insensitive, an ASCII
/// approximation of `localeCompare`).
pub fn group_tools(tools: &[HostToolRow]) -> Vec<ToolGroup<'_>> {
    let mut buckets: Vec<(String, Vec<&HostToolRow>)> = Vec::new();
    for tool in tools {
        let key = if tool.category.is_empty() {
            "other".to_owned()
        } else {
            tool.category.to_lowercase()
        };
        match buckets.iter_mut().find(|(existing, _)| *existing == key) {
            Some((_, bucket)) => bucket.push(tool),
            None => buckets.push((key, vec![tool])),
        }
    }
    let rank = |key: &str| CATEGORY_ORDER.iter().position(|known| *known == key);
    buckets.sort_by(|(a, _), (b, _)| match (rank(a), rank(b)) {
        (Some(x), Some(y)) => x.cmp(&y),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.cmp(b),
    });
    buckets
        .into_iter()
        .map(|(key, tools)| ToolGroup {
            label: category_label(&key),
            key,
            tools,
        })
        .collect()
}

#[cfg(test)]
#[path = "readiness_tests.rs"]
mod tests;
