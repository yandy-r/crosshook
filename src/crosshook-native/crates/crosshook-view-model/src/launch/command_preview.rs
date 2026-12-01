//! The highlighted launch command of the preview modal (Classic `commandPreviewTokens.ts`,
//! drawn by `HighlightedCommandBlock`): a comment line naming the method and executable, the
//! profile's custom environment, the wrappers, the Proton runner, the executable and up to
//! eight flags of the effective command.
//!
//! Pinned to Classic by the `command_preview` parity fixture.

use super::preview::{EnvVar, EnvVarSource, LaunchPreview};
use super::LaunchMethod;

/// How a token is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(test, derive(serde::Deserialize), serde(rename_all = "kebab-case"))]
pub enum TokenTone {
    /// Comments and separators.
    Comment,
    /// An environment variable name.
    EnvKey,
    /// A quoted value.
    Value,
    /// A program path.
    Binary,
    /// A flag or the `run` verb.
    Flag,
}

/// One piece of the highlighted command.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(test, derive(serde::Deserialize))]
pub struct CommandToken {
    /// The text, drawn as is.
    pub text: String,
    /// Its style.
    pub tone: TokenTone,
}

/// Flags of the effective command shown before the ellipsis.
pub const MAX_FLAG_TOKENS: usize = 8;
/// Longest method or executable name in the comment line, in UTF-16 units like Classic.
const MAX_DISPLAY_FIELD_LEN: usize = 64;

fn method_name(method: LaunchMethod) -> &'static str {
    match method {
        LaunchMethod::ProtonRun => "proton_run",
        LaunchMethod::SteamApplaunch => "steam_applaunch",
        LaunchMethod::Native => "native",
    }
}

/// Printable ASCII only, capped (`sanitizeDisplayField`).
fn display_field(value: &str) -> String {
    let printable: String = value.chars().filter(|c| matches!(c, ' '..='~')).collect();
    if printable.len() > MAX_DISPLAY_FIELD_LEN {
        format!("{}…", &printable[..MAX_DISPLAY_FIELD_LEN])
    } else {
        printable
    }
}

/// `^-{1,2}[a-zA-Z0-9][\w\-=.]*$`, and never a bare `--` (`isFlagToken`).
fn is_flag(part: &str) -> bool {
    let rest = part.strip_prefix("--").or_else(|| part.strip_prefix('-'));
    let Some(rest) = rest else {
        return false;
    };
    let mut chars = rest.chars();
    let first_ok = chars.next().is_some_and(|c| c.is_ascii_alphanumeric());
    first_ok && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '=' | '.'))
}

/// `JSON.stringify` of a string: quotes, backslash and control characters escaped.
fn json_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn custom_env(environment: Option<&[EnvVar]>) -> impl Iterator<Item = &EnvVar> {
    environment
        .unwrap_or_default()
        .iter()
        .filter(|var| var.source == EnvVarSource::ProfileCustom)
}

/// The tokens of `preview`'s highlighted command (`commandTokens`).
#[must_use]
pub fn command_tokens(preview: &LaunchPreview) -> Vec<CommandToken> {
    let mut tokens = Vec::new();
    let mut push = |text: &str, tone: TokenTone| {
        tokens.push(CommandToken {
            text: text.to_owned(),
            tone,
        });
    };
    push(
        &format!(
            "# {} launch preview",
            display_field(method_name(preview.resolved_method))
        ),
        TokenTone::Comment,
    );
    let name = if preview.game_executable_name.is_empty() {
        &preview.game_executable
    } else {
        &preview.game_executable_name
    };
    if !name.is_empty() {
        push(&format!(" for {}", display_field(name)), TokenTone::Comment);
    }
    push("\n", TokenTone::Comment);
    for var in custom_env(preview.environment.as_deref()) {
        push(&var.key, TokenTone::EnvKey);
        push("=", TokenTone::Comment);
        push(&json_string(&var.value), TokenTone::Value);
        push(" ", TokenTone::Comment);
    }
    for word in preview.wrappers.as_deref().unwrap_or_default() {
        let word = word.trim();
        if !word.is_empty() {
            push(word, TokenTone::Binary);
            push(" ", TokenTone::Comment);
        }
    }
    if let Some(proton) = preview
        .proton_setup
        .as_ref()
        .map(|setup| setup.proton_executable.as_str())
        .filter(|p| !p.is_empty())
    {
        push(proton, TokenTone::Binary);
        push(" run ", TokenTone::Flag);
    }
    push(&preview.game_executable, TokenTone::Binary);
    if let Some(command) = preview.effective_command.as_deref() {
        let flags: Vec<&str> = command.split_whitespace().filter(|p| is_flag(p)).collect();
        if !flags.is_empty() {
            push(" ", TokenTone::Comment);
            for flag in flags.iter().take(MAX_FLAG_TOKENS) {
                push(flag, TokenTone::Flag);
                push(" ", TokenTone::Comment);
            }
            if flags.len() > MAX_FLAG_TOKENS {
                push("…", TokenTone::Comment);
            }
        }
    }
    tokens
}

/// The highlighted command as plain text.
#[must_use]
pub fn command_text(tokens: &[CommandToken]) -> String {
    tokens.iter().map(|t| t.text.as_str()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_follow_classics_pattern() {
        for flag in ["--flag", "-b=1", "--x.y", "-a", "--opt0"] {
            assert!(is_flag(flag), "{flag}");
        }
        for word in ["--", "-", "-=bad", "---x", "run", "/games/x", "--a!"] {
            assert!(!is_flag(word), "{word}");
        }
    }

    #[test]
    fn values_are_quoted_like_json_stringify() {
        assert_eq!(
            json_string("a\"b\\c\nd\te\u{1}é"),
            r#""a\"b\\c\nd\te\u0001é""#
        );
    }
}
