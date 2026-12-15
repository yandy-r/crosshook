use std::collections::BTreeMap;

use crate::launch::request::{
    drop_reserved_custom_env, validate, validate_all, ValidationError, ValidationSeverity,
};
use crate::protondb::{BLOCKED_ENV_KEY_PREFIXES, RESERVED_ENV_KEYS};

use crate::launch::test_support::{proton_request, steam_request};

#[test]
fn proton_run_validates_with_custom_env_vars() {
    let (_temp_dir, mut request) = proton_request();
    request
        .custom_env_vars
        .insert("DXVK_ASYNC".to_string(), "1".to_string());
    assert_eq!(validate(&request), Ok(()));
    assert!(validate_all(&request).is_empty());
}

/// Every reserved key, as written, lowercased, mixed case and padded, plus a
/// key under each blocked prefix.
fn reserved_key_spellings() -> Vec<String> {
    let mixed = |key: &str| -> String {
        key.chars()
            .enumerate()
            .map(|(i, c)| {
                if i % 2 == 0 {
                    c.to_ascii_lowercase()
                } else {
                    c
                }
            })
            .collect()
    };
    let mut keys = Vec::new();
    for key in RESERVED_ENV_KEYS {
        keys.push((*key).to_string());
        keys.push(key.to_ascii_lowercase());
        keys.push(mixed(key));
        keys.push(format!(" {} ", mixed(key)));
    }
    for prefix in BLOCKED_ENV_KEY_PREFIXES {
        keys.push(format!("{prefix}ANYTHING"));
        keys.push(format!("{}anything", prefix.to_ascii_lowercase()));
    }
    keys
}

#[test]
fn reserved_custom_env_keys_do_not_fail_validation() {
    for key in reserved_key_spellings() {
        let (_temp_dir, mut request) = proton_request();
        request.custom_env_vars.insert(key.clone(), "/tmp/x".into());
        assert_eq!(validate(&request), Ok(()), "{key:?}");
        let issues = validate_all(&request);
        assert_eq!(issues.len(), 1, "{key:?}");
        assert_eq!(
            issues[0].code.as_deref(),
            Some("custom_env_var_reserved_key"),
            "{key:?}"
        );
        assert_eq!(issues[0].severity, ValidationSeverity::Warning, "{key:?}");
    }
}

#[test]
fn drop_reserved_custom_env_removes_every_reserved_spelling_with_a_warning() {
    for key in reserved_key_spellings() {
        let (_temp_dir, mut request) = proton_request();
        request.custom_env_vars.insert(key.clone(), "/tmp/x".into());
        request
            .custom_env_vars
            .insert("DXVK_ASYNC".into(), "1".into());

        let warnings = drop_reserved_custom_env(&mut request);

        assert_eq!(
            request.custom_env_vars,
            BTreeMap::from([("DXVK_ASYNC".to_string(), "1".to_string())]),
            "{key:?}"
        );
        assert_eq!(warnings.len(), 1, "{key:?}");
        assert_eq!(warnings[0].severity, ValidationSeverity::Warning);
        assert_eq!(
            warnings[0].message,
            ValidationError::CustomEnvVarReservedKey(key.trim().to_string()).message()
        );
    }
}

#[test]
fn drop_reserved_custom_env_keeps_lookalike_keys() {
    let (_temp_dir, mut request) = proton_request();
    request.custom_env_vars = ["LD", "PATHS", "MY_PATH", "XLD_PRELOAD", "STEAM_COMPAT"]
        .into_iter()
        .map(|key| (key.to_string(), "1".to_string()))
        .collect();
    let before = request.custom_env_vars.clone();
    assert!(drop_reserved_custom_env(&mut request).is_empty());
    assert_eq!(request.custom_env_vars, before);
}

#[test]
fn validate_rejects_custom_env_key_with_equals() {
    let (_temp_dir, mut request) = proton_request();
    request
        .custom_env_vars
        .insert("A=B".to_string(), "1".to_string());
    assert_eq!(
        validate(&request),
        Err(ValidationError::CustomEnvVarKeyContainsEquals)
    );
}

#[test]
fn validate_rejects_whitespace_only_custom_env_key() {
    let (_temp_dir, mut request) = proton_request();
    request
        .custom_env_vars
        .insert("   ".to_string(), "1".to_string());
    assert_eq!(
        validate(&request),
        Err(ValidationError::CustomEnvVarKeyEmpty)
    );
}

#[test]
fn validate_rejects_nul_in_custom_env_key_and_value() {
    let (_temp_dir, mut request) = proton_request();
    request
        .custom_env_vars
        .insert("A\0B".to_string(), "1".to_string());
    assert_eq!(
        validate(&request),
        Err(ValidationError::CustomEnvVarKeyContainsNul)
    );

    let (_temp_dir, mut request) = proton_request();
    request
        .custom_env_vars
        .insert("FOO".to_string(), "bar\0baz".to_string());
    assert_eq!(
        validate(&request),
        Err(ValidationError::CustomEnvVarValueContainsNul)
    );
}

#[test]
fn validate_all_collects_multiple_custom_env_issues() {
    let (_temp_dir, mut request) = steam_request();
    request.custom_env_vars = BTreeMap::from([
        ("WINEPREFIX".to_string(), "1".to_string()),
        ("BAD=KEY".to_string(), "1".to_string()),
    ]);
    let issues = validate_all(&request);
    assert_eq!(issues.len(), 2);
    assert!(issues
        .iter()
        .any(|issue| { issue.code.as_deref() == Some("custom_env_var_reserved_key") }));
    assert!(issues
        .iter()
        .any(|issue| { issue.code.as_deref() == Some("custom_env_var_key_contains_equals") }));
}

#[test]
fn validate_rejects_custom_env_keys_that_are_not_shell_identifiers() {
    // The Flatpak launch sources these from a file, where bash cannot assign
    // them; natively they would be set, so the launch rejects them everywhere.
    for key in ["DXVK-HUD", "FOO.BAR", "1ABC", " FOO", "FOO "] {
        let (_temp_dir, mut request) = proton_request();
        request
            .custom_env_vars
            .insert(key.to_string(), "1".to_string());
        assert_eq!(
            validate(&request),
            Err(ValidationError::CustomEnvVarKeyInvalidName(key.to_string())),
            "{key:?}"
        );
    }
}

#[test]
fn validate_accepts_shell_identifier_custom_env_keys() {
    let (_temp_dir, mut request) = proton_request();
    request.custom_env_vars = BTreeMap::from([
        ("DXVK_HUD".to_string(), "1".to_string()),
        ("_PRIVATE".to_string(), "1".to_string()),
        ("mangohud2".to_string(), "1".to_string()),
    ]);
    assert_eq!(validate(&request), Ok(()));
}

#[test]
fn validate_all_reports_invalid_custom_env_key_name() {
    let (_temp_dir, mut request) = proton_request();
    request.custom_env_vars = BTreeMap::from([("1ABC".to_string(), "1".to_string())]);
    let issues = validate_all(&request);
    assert!(issues
        .iter()
        .any(|issue| issue.code.as_deref() == Some("custom_env_var_key_invalid_name")));
}

/// A key typed with surrounding whitespace reaches every launch path trimmed
/// (YAN-1520): the request sent over IPC is canonical before validation and
/// before any builder reads it.
#[test]
fn padded_custom_env_keys_are_trimmed_before_any_builder_sees_them() {
    let request: crate::launch::request::LaunchRequest = serde_json::from_str(
        r#"{"method":"proton_run","custom_env_vars":{"DXVK_ASYNC ":"1"," PROTON_LOG":"1"}}"#,
    )
    .unwrap();
    assert_eq!(
        request.custom_env_vars,
        BTreeMap::from([
            ("DXVK_ASYNC".to_string(), "1".to_string()),
            ("PROTON_LOG".to_string(), "1".to_string()),
        ])
    );

    let mut env = BTreeMap::new();
    crate::launch::runtime_helpers::merge_optimization_and_custom_into_map(
        &mut env,
        &[],
        &request.custom_env_vars,
    );
    assert_eq!(env.get("DXVK_ASYNC").map(String::as_str), Some("1"));
    assert!(env.keys().all(|key| key.trim() == key));
}

#[test]
fn invalid_custom_env_key_name_message_escapes_control_characters() {
    let message =
        ValidationError::CustomEnvVarKeyInvalidName("FOO\u{1b}[2JBAR\n".to_string()).message();
    assert!(!message.chars().any(char::is_control), "{message:?}");
    assert!(message.contains("FOO\\u{1b}[2JBAR\\n"), "{message}");
}
