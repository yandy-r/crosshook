use std::collections::BTreeMap;

use crate::profile::GamescopeConfig;

use super::super::{
    command_arguments::{resolve_command_arguments_for_method, CommandArgumentResolveError},
    request::{ValidationError, METHOD_PROTON_RUN, METHOD_STEAM_APPLAUNCH},
    runtime_helpers::build_gamescope_args,
};
use super::directives::resolve_launch_directives_for_method;

/// Escapes a Steam launch-options env **value** (the portion after `KEY=`) so a space-separated
/// prefix line stays a single token per assignment when Steam/shell parses it.
///
/// Safe bare values are emitted unchanged. Values containing whitespace or shell-sensitive
/// characters are wrapped in double quotes with minimal backslash escapes inside the quotes.
pub fn escape_steam_token(value: &str) -> String {
    let needs_quotes = value.is_empty()
        || value.chars().any(|ch| {
            ch.is_whitespace()
                || matches!(
                    ch,
                    '$' | ';' | '"' | '\'' | '\\' | '`' | '\n' | '\r' | '|' | '&' | '<' | '>'
                )
        });

    if !needs_quotes {
        return value.to_string();
    }

    let mut out = String::with_capacity(value.len().saturating_add(2));
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '$' => out.push_str("\\$"),
            '`' => out.push_str("\\`"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

fn command_argument_resolve_error(error: CommandArgumentResolveError) -> ValidationError {
    match error {
        CommandArgumentResolveError::Unknown(argument_id) => {
            ValidationError::UnknownCommandArgument(argument_id)
        }
        CommandArgumentResolveError::Duplicate(argument_id) => {
            ValidationError::DuplicateCommandArgument(argument_id)
        }
        CommandArgumentResolveError::NotSupportedForMethod {
            argument_id,
            method,
        } => ValidationError::CommandArgumentNotSupportedForMethod {
            argument_id,
            method,
        },
        CommandArgumentResolveError::Incompatible { first, second } => {
            ValidationError::IncompatibleCommandArguments { first, second }
        }
        CommandArgumentResolveError::UnsupportedLaunchMethod(method) => {
            ValidationError::CommandArgumentsUnsupportedForMethod(method)
        }
    }
}

fn resolve_steam_command_argument_tokens(
    enabled_argument_ids: Option<&[String]>,
    custom_command_args: Option<&[String]>,
    resolved_argument_tokens: Option<&[String]>,
) -> Result<Vec<String>, ValidationError> {
    if let Some(tokens) = resolved_argument_tokens {
        return Ok(tokens.to_vec());
    }

    let enabled_argument_ids = enabled_argument_ids.unwrap_or(&[]);
    let custom_command_args = custom_command_args.unwrap_or(&[]);

    if enabled_argument_ids.is_empty() && custom_command_args.is_empty() {
        return Ok(Vec::new());
    }

    let resolved = resolve_command_arguments_for_method(
        enabled_argument_ids,
        custom_command_args,
        METHOD_STEAM_APPLAUNCH,
    )
    .map_err(command_argument_resolve_error)?;

    Ok(resolved.tokens)
}

/// Builds a single-line Steam per-game "Launch Options" string: `KEY=val ... wrappers %command% [args]`.
///
/// Uses the same option-ID → env/wrapper mapping as `proton_run` launches, then appends
/// `custom_env_vars` as `KEY=value` tokens so profile custom values override optimization keys
/// when Steam evaluates the prefix (later assignments win).
///
/// When `gamescope` is `Some` and enabled, the gamescope compositor is inserted as a wrapper
/// before `%command%`: `gamescope [args] -- [other wrappers] %command%`. If `mangohud` is among
/// the optimization wrappers, it is replaced with `--mangoapp` on the gamescope args (same swap
/// as the `proton_run` launch path).
pub fn build_steam_launch_options_command(
    enabled_option_ids: &[String],
    custom_env_vars: &BTreeMap<String, String>,
    gamescope: Option<&GamescopeConfig>,
) -> Result<String, ValidationError> {
    build_steam_launch_options_command_with_arguments(
        enabled_option_ids,
        custom_env_vars,
        gamescope,
        None,
        None,
        None,
    )
}

/// Like [`build_steam_launch_options_command`], but appends resolved game argv tokens after `%command%`.
///
/// Pass `resolved_argument_tokens` when the caller has already resolved IDs/custom args; otherwise
/// supply `enabled_argument_ids` / `custom_command_args` and this function resolves them for
/// `steam_applaunch`.
pub fn build_steam_launch_options_command_with_arguments(
    enabled_option_ids: &[String],
    custom_env_vars: &BTreeMap<String, String>,
    gamescope: Option<&GamescopeConfig>,
    enabled_argument_ids: Option<&[String]>,
    custom_command_args: Option<&[String]>,
    resolved_argument_tokens: Option<&[String]>,
) -> Result<String, ValidationError> {
    let directives = resolve_launch_directives_for_method(enabled_option_ids, METHOD_PROTON_RUN)?;
    let mut parts: Vec<String> = directives
        .env
        .iter()
        .map(|(key, value)| format!("{}={}", key, escape_steam_token(value)))
        .collect();
    for (key, value) in custom_env_vars {
        let trimmed_key = key.trim();
        if trimmed_key.is_empty() {
            continue;
        }
        // The key is written as is into shell text: anything but an
        // identifier could carry shell syntax (an imported profile's key).
        if !is_shell_identifier(trimmed_key) {
            return Err(ValidationError::CustomEnvVarKeyNotShellSafe(
                trimmed_key.to_owned(),
            ));
        }
        parts.push(format!(
            "{}={}",
            trimmed_key,
            escape_steam_token(value.as_str())
        ));
    }

    let gamescope_active = gamescope.is_some_and(|cfg| cfg.enabled);
    if gamescope_active {
        let cfg = gamescope.unwrap();
        let mut gs_args = build_gamescope_args(cfg);

        // Mangohud↔mangoapp swap: when gamescope wraps the process, mangohud is replaced with
        // gamescope's built-in --mangoapp integration (same logic as proton_run in script_runner).
        let has_mangohud = directives.wrappers.iter().any(|w| w.trim() == "mangohud");
        if has_mangohud {
            gs_args.push("--mangoapp".into());
        }

        parts.push("gamescope".to_string());
        for arg in &gs_args {
            parts.push(escape_steam_token(arg));
        }
        parts.push("--".to_string());

        // Add remaining wrappers, excluding mangohud if swapped to mangoapp.
        let wrappers: Vec<&String> = if has_mangohud {
            directives
                .wrappers
                .iter()
                .filter(|w| w.trim() != "mangohud")
                .collect()
        } else {
            directives.wrappers.iter().collect()
        };
        parts.extend(wrappers.into_iter().cloned());
    } else {
        parts.extend(directives.wrappers);
    }

    parts.push("%command%".to_string());

    let argument_tokens = resolve_steam_command_argument_tokens(
        enabled_argument_ids,
        custom_command_args,
        resolved_argument_tokens,
    )?;
    for token in argument_tokens {
        parts.push(escape_steam_token(&token));
    }

    Ok(parts.join(" "))
}

/// Whether `key` is a POSIX shell identifier: ASCII letters, digits and `_`,
/// not starting with a digit.
fn is_shell_identifier(key: &str) -> bool {
    let mut chars = key.chars();
    chars
        .next()
        .is_some_and(|first| first == '_' || first.is_ascii_alphabetic())
        && chars.all(|c| c == '_' || c.is_ascii_alphanumeric())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn write_executable_file(path: &std::path::Path) {
        fs::write(path, b"test").expect("write file");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;

            let mut permissions = fs::metadata(path).expect("metadata").permissions();
            permissions.set_mode(0o755);
            fs::set_permissions(path, permissions).expect("chmod");
        }
    }

    #[test]
    fn steam_launch_options_empty_is_percent_command_percent() {
        // This test uses global_catalog via resolve_launch_directives_for_method,
        // but with empty IDs it short-circuits before touching the catalog.
        let command = build_steam_launch_options_command(&[], &BTreeMap::new(), None)
            .expect("empty steam command");
        assert_eq!(command, "%command%");
    }

    #[test]
    fn escape_steam_token_quotes_values_with_whitespace_and_metacharacters() {
        assert_eq!(escape_steam_token("1"), "1");
        assert_eq!(escape_steam_token("a b"), "\"a b\"");
        assert_eq!(escape_steam_token("a$b"), "\"a\\$b\"");
        assert_eq!(escape_steam_token("say \"hi\""), "\"say \\\"hi\\\"\"");
        assert_eq!(escape_steam_token("x\ny"), "\"x\\ny\"");
        assert_eq!(escape_steam_token(""), "\"\"");
    }

    #[test]
    fn steam_launch_options_trims_custom_env_keys() {
        // Empty optimization IDs — short-circuits before catalog access
        let custom = BTreeMap::from([(" DXVK_ASYNC ".to_string(), "1".to_string())]);
        let command =
            build_steam_launch_options_command(&[], &custom, None).expect("steam command");
        assert_eq!(command, "DXVK_ASYNC=1 %command%");
    }

    #[test]
    fn steam_launch_options_escapes_custom_values_with_shell_sensitive_chars() {
        // Empty optimization IDs — short-circuits before catalog access
        let custom = BTreeMap::from([("FOO".to_string(), "a b".to_string())]);
        let command =
            build_steam_launch_options_command(&[], &custom, None).expect("steam command");
        assert_eq!(command, "FOO=\"a b\" %command%");
    }

    #[test]
    fn steam_launch_options_with_gamescope_basic() {
        let cfg = GamescopeConfig {
            enabled: true,
            internal_width: Some(2560),
            internal_height: Some(1440),
            fullscreen: true,
            ..Default::default()
        };
        let command = build_steam_launch_options_command(&[], &BTreeMap::new(), Some(&cfg))
            .expect("steam command with gamescope");
        assert_eq!(command, "gamescope -w 2560 -h 1440 -f -- %command%");
    }

    #[test]
    fn steam_launch_options_gamescope_disabled_unchanged() {
        let cfg = GamescopeConfig {
            enabled: false,
            internal_width: Some(1920),
            internal_height: Some(1080),
            ..Default::default()
        };
        let command = build_steam_launch_options_command(&[], &BTreeMap::new(), Some(&cfg))
            .expect("steam command with disabled gamescope");
        assert_eq!(command, "%command%");
    }

    #[test]
    fn steam_launch_options_gamescope_mangohud_swap() {
        let temp_dir = tempfile::tempdir().expect("temp dir");
        let mangohud_path = temp_dir.path().join("mangohud");
        write_executable_file(&mangohud_path);
        let _command_search_path =
            crate::launch::test_support::ScopedCommandSearchPath::new(temp_dir.path());

        let cfg = GamescopeConfig {
            enabled: true,
            fullscreen: true,
            ..Default::default()
        };
        let ids = vec!["show_mangohud_overlay".to_string()];
        let command = build_steam_launch_options_command(&ids, &BTreeMap::new(), Some(&cfg))
            .expect("steam command with gamescope + mangohud");
        // mangohud should be removed from wrappers and --mangoapp added to gamescope args
        assert_eq!(command, "gamescope -f --mangoapp -- %command%");
        assert!(!command.contains(" mangohud "));
    }

    #[test]
    fn steam_launch_options_gamescope_extra_args_escaped() {
        let cfg = GamescopeConfig {
            enabled: true,
            extra_args: vec!["--some flag".to_string()],
            ..Default::default()
        };
        let command = build_steam_launch_options_command(&[], &BTreeMap::new(), Some(&cfg))
            .expect("steam command with extra args");
        assert_eq!(command, "gamescope \"--some flag\" -- %command%");
    }

    #[test]
    fn steam_launch_options_with_empty_command_arguments_unchanged() {
        let command = build_steam_launch_options_command_with_arguments(
            &[],
            &BTreeMap::new(),
            None,
            Some(&[]),
            Some(&[]),
            None,
        )
        .expect("steam command");
        assert_eq!(command, "%command%");
    }

    #[test]
    fn steam_launch_options_curated_command_argument_after_percent_command() {
        let enabled_argument_ids = vec!["force_vulkan".to_string()];
        let command = build_steam_launch_options_command_with_arguments(
            &[],
            &BTreeMap::new(),
            None,
            Some(&enabled_argument_ids),
            Some(&[]),
            None,
        )
        .expect("steam command with curated arg");
        assert_eq!(command, "%command% -force-vulkan");
    }

    #[test]
    fn steam_launch_options_custom_command_argument_after_percent_command() {
        let custom_args = vec!["-windowed".to_string()];
        let command = build_steam_launch_options_command_with_arguments(
            &[],
            &BTreeMap::new(),
            None,
            Some(&[]),
            Some(&custom_args),
            None,
        )
        .expect("steam command with custom arg");
        assert_eq!(command, "%command% -windowed");
    }

    #[test]
    fn steam_launch_options_curated_then_custom_argument_ordering() {
        let enabled_argument_ids = vec!["force_dx11".to_string()];
        let custom_args = vec![
            "+set".to_string(),
            "com_skipIntroVideo".to_string(),
            "1".to_string(),
        ];
        let command = build_steam_launch_options_command_with_arguments(
            &[],
            &BTreeMap::new(),
            None,
            Some(&enabled_argument_ids),
            Some(&custom_args),
            None,
        )
        .expect("steam command with curated and custom args");
        assert_eq!(command, "%command% -dx11 +set com_skipIntroVideo 1");
    }

    #[test]
    fn steam_launch_options_command_argument_quoting_for_spaces_and_metacharacters() {
        let custom_args = vec!["--cfg=\"C:\\My Games\\config.ini\"".to_string()];
        let command = build_steam_launch_options_command_with_arguments(
            &[],
            &BTreeMap::new(),
            None,
            Some(&[]),
            Some(&custom_args),
            None,
        )
        .expect("steam command with quoted custom arg");
        assert_eq!(
            command,
            "%command% \"--cfg=\\\"C:\\\\My Games\\\\config.ini\\\"\""
        );
    }

    #[test]
    fn steam_launch_options_resolved_argument_tokens_bypass_resolution() {
        let resolved = vec!["--skip-launcher".to_string(), "extra flag".to_string()];
        let command = build_steam_launch_options_command_with_arguments(
            &[],
            &BTreeMap::new(),
            None,
            None,
            None,
            Some(&resolved),
        )
        .expect("steam command with pre-resolved args");
        assert_eq!(command, "%command% --skip-launcher \"extra flag\"");
    }

    #[test]
    fn steam_launch_options_gamescope_mangohud_wrapper_ordering_with_command_arguments() {
        let temp_dir = tempfile::tempdir().expect("temp dir");
        let mangohud_path = temp_dir.path().join("mangohud");
        write_executable_file(&mangohud_path);
        let _command_search_path =
            crate::launch::test_support::ScopedCommandSearchPath::new(temp_dir.path());

        let cfg = GamescopeConfig {
            enabled: true,
            fullscreen: true,
            ..Default::default()
        };
        let ids = vec!["show_mangohud_overlay".to_string()];
        let enabled_argument_ids = vec!["skip_launcher".to_string()];
        let custom_args = vec!["-nolog".to_string()];
        let command = build_steam_launch_options_command_with_arguments(
            &ids,
            &BTreeMap::new(),
            Some(&cfg),
            Some(&enabled_argument_ids),
            Some(&custom_args),
            None,
        )
        .expect("steam command with gamescope, mangohud, and args");
        assert_eq!(
            command,
            "gamescope -f --mangoapp -- %command% --skip-launcher -nolog"
        );
    }

    #[test]
    fn a_custom_env_key_that_is_not_a_shell_identifier_is_refused() {
        for key in ["SAFE;curl x;#", "A B", "$(id)", "1ABC", "A-B"] {
            let vars = BTreeMap::from([(key.to_string(), "1".to_string())]);
            assert_eq!(
                build_steam_launch_options_command(&[], &vars, None),
                Err(ValidationError::CustomEnvVarKeyNotShellSafe(
                    key.to_string()
                )),
                "{key}"
            );
        }
        let vars = BTreeMap::from([
            ("dxvk_hud".to_string(), "fps".to_string()),
            ("_A1".to_string(), "1".to_string()),
        ]);
        let line = build_steam_launch_options_command(&[], &vars, None).expect("line");
        assert!(
            line.contains("_A1=1") && line.contains("dxvk_hud=fps"),
            "{line}"
        );
    }
}
