//! Conversions from `crosshook-core` / `crosshook-app` readiness types
//! (`app` feature).
//!
//! The severity `match` is exhaustive on purpose: a new core variant must
//! fail to compile here instead of silently mapping to something else.

use crosshook_app::services::onboarding::CachedHostReadinessSnapshot;
use crosshook_core::onboarding::{
    HostToolCheckResult, ReadinessCheckResult, SteamDeckCaveats, UmuInstallGuidance,
};
use crosshook_core::profile::health::{HealthIssue, HealthIssueSeverity};

use super::readiness::{
    CheckSeverity, DeckCaveats, HostToolRow, ReadinessCheck, ReadinessSnapshot, UmuGuidance,
};

/// The scheme a documentation link must have to be kept.
const HTTPS_SCHEME: &str = "https://";

/// `Some(text)` unless the backend sent an empty or blank string for an
/// optional value (Classic tests these with a truthy or trimmed check).
pub(crate) fn non_blank(text: &str) -> Option<String> {
    (!text.trim().is_empty()).then(|| text.to_owned())
}

/// The catalog can come from a user override file, so its text is untrusted.
/// A documentation URL is kept only when it is a well-formed `https://` URL
/// (scheme in any case): every character is printable ASCII with no
/// backslash, and the authority ([`valid_authority`]) has a host, no
/// userinfo (`https://github.com@evil.example/` would really open
/// `evil.example`) and at most a valid port. A view therefore never offers a
/// `file://`, `http://` or disguised link.
pub(crate) fn https_url(url: &str) -> Option<String> {
    let url = url.trim();
    let rest = url
        .get(..HTTPS_SCHEME.len())
        .filter(|scheme| scheme.eq_ignore_ascii_case(HTTPS_SCHEME))
        .and_then(|_| url.get(HTTPS_SCHEME.len()..))?;
    let printable = url.chars().all(|c| c.is_ascii_graphic() && c != '\\');
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    (printable && valid_authority(authority)).then(|| url.to_owned())
}

/// `host[:port]` with no userinfo: the host is a non-empty name without
/// `:`, `[` or `]`, or a bracketed IPv6 literal (hex digits, `:` and `.`);
/// the port, when present, is empty or a number from 0 to 65535.
fn valid_authority(authority: &str) -> bool {
    let (host_ok, port) = match authority.strip_prefix('[') {
        Some(bracketed) => {
            let Some((host, after)) = bracketed.split_once(']') else {
                return false;
            };
            let port = match after {
                "" => None,
                after => match after.strip_prefix(':') {
                    Some(port) => Some(port),
                    None => return false,
                },
            };
            let ipv6 = !host.is_empty()
                && host
                    .chars()
                    .all(|c| c.is_ascii_hexdigit() || c == ':' || c == '.');
            (ipv6, port)
        }
        None => {
            let (host, port) = match authority.rsplit_once(':') {
                Some((host, port)) => (host, Some(port)),
                None => (authority, None),
            };
            let name = !host.is_empty() && !host.contains([':', '[', ']', '@']);
            (name, port)
        }
    };
    let port_ok = port.is_none_or(|port| {
        port.is_empty()
            || (port.len() <= 5
                && port.chars().all(|c| c.is_ascii_digit())
                && port
                    .parse::<u32>()
                    .is_ok_and(|port| port <= u32::from(u16::MAX)))
    });
    host_ok && port_ok
}

/// A character that must never reach a shell or a single-line label: a
/// control character, a line or paragraph separator, or an invisible
/// default-ignorable or format character (zero-width, direction marks and
/// overrides, isolates, the Arabic letter mark, word joiners, variation
/// selectors, tags, the byte-order mark) that can make a command read
/// differently from what it runs. It is the default-ignorable and format set
/// the widgets sanitizer flattens.
fn is_unsafe_char(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{00AD}'
                | '\u{034F}'
                | '\u{0600}'..='\u{0605}'
                | '\u{061C}'
                | '\u{06DD}'
                | '\u{070F}'
                | '\u{08E2}'
                | '\u{115F}'..='\u{1160}'
                | '\u{17B4}'..='\u{17B5}'
                | '\u{180B}'..='\u{180F}'
                | '\u{200B}'..='\u{200F}'
                | '\u{2028}'..='\u{202E}'
                | '\u{2060}'..='\u{206F}'
                | '\u{3164}'
                | '\u{FE00}'..='\u{FE0F}'
                | '\u{FEFF}'
                | '\u{FFA0}'
                | '\u{FFF0}'..='\u{FFFB}'
                | '\u{1BCA0}'..='\u{1BCA3}'
                | '\u{1D173}'..='\u{1D17A}'
                | '\u{E0000}'..='\u{E0FFF}'
        )
}

/// A command is kept, trimmed, only when it is non-blank and has no unsafe
/// character ([`is_unsafe_char`]) once surrounding whitespace is removed: a
/// newline inside would run a second command when the text is pasted into a
/// shell, and a bidi override would hide what it runs. A trailing newline from
/// a multi-line catalog string is whitespace, not a second command.
pub(crate) fn plain_command(text: &str) -> Option<String> {
    non_blank(text.trim()).filter(|text| !text.chars().any(is_unsafe_char))
}

/// Prose shown on a row (a check message or remediation, which core can
/// build from catalog text): every unsafe character becomes a space, so the
/// text stays one paragraph and keeps its words.
fn plain_text(text: &str) -> String {
    text.chars()
        .map(|c| if is_unsafe_char(c) { ' ' } else { c })
        .collect()
}

impl From<&HealthIssueSeverity> for CheckSeverity {
    fn from(severity: &HealthIssueSeverity) -> Self {
        match severity {
            HealthIssueSeverity::Error => Self::Error,
            HealthIssueSeverity::Warning => Self::Warning,
            HealthIssueSeverity::Info => Self::Info,
        }
    }
}

impl From<&HealthIssue> for ReadinessCheck {
    fn from(issue: &HealthIssue) -> Self {
        Self {
            field: issue.field.clone(),
            path: issue.path.clone(),
            message: plain_text(&issue.message),
            severity: (&issue.severity).into(),
            remediation: non_blank(&plain_text(&issue.remediation)),
        }
    }
}

impl From<&HostToolCheckResult> for HostToolRow {
    fn from(tool: &HostToolCheckResult) -> Self {
        let guidance = tool.install_guidance.as_ref();
        Self {
            tool_id: tool.tool_id.clone(),
            display_name: tool.display_name.clone(),
            category: tool.category.clone(),
            is_available: tool.is_available,
            is_required: tool.is_required,
            install_distro_family: guidance.and_then(|guidance| non_blank(&guidance.distro_family)),
            install_command: guidance.and_then(|guidance| plain_command(&guidance.command)),
            alternatives: guidance.and_then(|guidance| non_blank(&guidance.alternatives)),
            docs_url: https_url(&tool.docs_url),
        }
    }
}

impl From<&UmuInstallGuidance> for UmuGuidance {
    fn from(guidance: &UmuInstallGuidance) -> Self {
        Self {
            install_command: plain_command(&guidance.install_command),
            docs_url: https_url(&guidance.docs_url),
            description: guidance.description.clone(),
        }
    }
}

impl From<&SteamDeckCaveats> for DeckCaveats {
    fn from(caveats: &SteamDeckCaveats) -> Self {
        Self {
            description: caveats.description.clone(),
            items: caveats.items.clone(),
            docs_url: https_url(&caveats.docs_url),
        }
    }
}

/// A live probe result. `checked_at` stays `None`: the bridge stamps it with
/// the finish time's display label before the answer reaches the wizard
/// ([`super::OnboardingIntent::ChecksFinished`]).
impl From<&ReadinessCheckResult> for ReadinessSnapshot {
    fn from(result: &ReadinessCheckResult) -> Self {
        Self {
            checks: result.checks.iter().map(Into::into).collect(),
            tools: result.tool_checks.iter().map(Into::into).collect(),
            detected_distro_family: result.detected_distro_family.clone(),
            all_passed: result.all_passed,
            critical_failures: result.critical_failures,
            warnings: result.warnings,
            umu_guidance: result.umu_install_guidance.as_ref().map(Into::into),
            deck_caveats: result.steam_deck_caveats.as_ref().map(Into::into),
            checked_at: None,
        }
    }
}

/// The last persisted probe. It carries no check rows, umu guidance or Deck
/// caveats. `checked_at` stays `None`: the stored RFC3339 stamp is not a
/// display label, so the bridge formats it for the user's locale and time
/// zone and sets it.
impl From<&CachedHostReadinessSnapshot> for ReadinessSnapshot {
    fn from(cached: &CachedHostReadinessSnapshot) -> Self {
        Self {
            checks: Vec::new(),
            tools: cached.tool_checks.iter().map(Into::into).collect(),
            detected_distro_family: cached.detected_distro_family.clone(),
            all_passed: cached.all_passed,
            critical_failures: cached.critical_failures,
            warnings: cached.warnings,
            umu_guidance: None,
            deck_caveats: None,
            checked_at: None,
        }
    }
}
