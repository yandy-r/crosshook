//! `app` feature: the view-model's reserved-key mirror agrees with core's
//! one definition, `crosshook_core::protondb::is_reserved_env_key`.

use proptest::prelude::*;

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

/// Every reserved key in lower, upper and mixed case, each plain and padded,
/// both blocked prefixes (either case), and near misses.
fn corpus() -> Vec<String> {
    let mut keys = Vec::new();
    for key in RESERVED_ENV_KEYS {
        for variant in [key.to_ascii_lowercase(), (*key).to_owned(), mixed(key)] {
            keys.push(variant.clone());
            keys.push(format!(" \t{variant} \n"));
        }
    }
    for prefix in BLOCKED_ENV_KEY_PREFIXES {
        keys.push(format!("{prefix}APPID"));
        keys.push(format!(" {}anything ", prefix.to_ascii_lowercase()));
    }
    for near in [
        "LD",
        "STEAM_COMPAT",
        "dxvk_hud",
        "PATH_SUFFIX",
        "DXVK_HUD",
        "WINEPREFIXES",
        "ld",
        "steam_compat",
        "",
        "   ",
    ] {
        keys.push(near.to_owned());
    }
    keys
}

#[test]
fn reserved_key_lists_match_core() {
    assert_eq!(
        RESERVED_ENV_KEYS,
        crosshook_core::protondb::RESERVED_ENV_KEYS
    );
    assert_eq!(
        BLOCKED_ENV_KEY_PREFIXES,
        crosshook_core::protondb::BLOCKED_ENV_KEY_PREFIXES
    );
}

#[test]
fn reserved_key_mirror_agrees_with_core_over_the_corpus() {
    let corpus = corpus();
    assert!(
        corpus.iter().any(|key| is_reserved_env_key(key)),
        "corpus has reserved keys"
    );
    assert!(
        corpus.iter().any(|key| !is_reserved_env_key(key)),
        "corpus has near misses"
    );
    for key in &corpus {
        assert_eq!(
            is_reserved_env_key(key),
            crosshook_core::protondb::is_reserved_env_key(key),
            "{key:?}"
        );
    }
}

proptest! {
    #[test]
    fn reserved_key_mirror_agrees_with_core(value in "[A-Za-z_ ]{0,16}") {
        prop_assert_eq!(
            is_reserved_env_key(&value),
            crosshook_core::protondb::is_reserved_env_key(&value)
        );
    }
}
