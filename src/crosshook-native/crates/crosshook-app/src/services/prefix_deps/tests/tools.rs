//! Tool selection, Steam App ID and Proton build tests (S1–S9, D13).

use std::cell::Cell;

use crosshook_core::prefix_deps::PrefixDepsTool;
use crosshook_core::profile::GameProfile;

use super::super::{
    is_steam_compatdata_prefix, profile_proton_path, profile_steam_app_id, resolve_tool,
    ResolvedTool, ToolContext, ToolSelectionError,
};
use super::fakes::detection;

const PROTONTRICKS: &str = "/opt/tools/protontricks";
const WINETRICKS_ON_PATH: &str = "winetricks";
const PROTON: &str = "/opt/proton/GE-Proton9/proton";
const STEAM_PREFIX: &str = "/games/steamapps/compatdata/570";

fn protontricks() -> crosshook_core::prefix_deps::BinaryDetectionResult {
    detection(Some(PROTONTRICKS), Some(PrefixDepsTool::Protontricks))
}

/// winetricks found on PATH (not a settings override).
fn winetricks() -> crosshook_core::prefix_deps::BinaryDetectionResult {
    let mut found = detection(
        Some("/opt/tools/winetricks"),
        Some(PrefixDepsTool::Winetricks),
    );
    found.source = "path".to_string();
    found
}

/// Context of a Steam-launched profile whose prefix is `prefix`.
fn steam<'a>(app_id: Option<&'a str>, prefix: &'a str) -> ToolContext<'a> {
    ToolContext {
        steam_app_id: app_id,
        proton_path: Some(PROTON),
        prefix_path: prefix,
        canonical_prefix_path: None,
        steam_launch: true,
    }
}

fn no_lookup() -> Option<String> {
    panic!("unexpected PATH lookup")
}

fn winetricks_tool(binary: &str) -> ResolvedTool {
    ResolvedTool {
        binary_path: binary.to_string(),
        tool: PrefixDepsTool::Winetricks,
        steam_app_id: None,
        proton_path: Some(PROTON.to_string()),
        fallback: None,
    }
}

#[test]
fn s1_app_id_parse_rejects_invalid_and_canonicalizes_valid_ids() {
    for invalid in [
        "",
        "  ",
        "0",
        "00",
        "abc",
        "-1",
        "+5",
        "--help",
        "4294967296",
    ] {
        let lookups = Cell::new(0);
        let result = resolve_tool(
            &protontricks(),
            &steam(Some(invalid), STEAM_PREFIX),
            || {
                lookups.set(lookups.get() + 1);
                None
            },
            no_lookup,
        );
        assert_eq!(
            result,
            Err(ToolSelectionError::ProtontricksNeedsAppId),
            "accepted {invalid:?}"
        );
        assert_eq!(lookups.get(), 1, "fallback not consulted for {invalid:?}");
    }
    for (raw, canonical) in [
        (" 12345 ", "12345"),
        ("007", "7"),
        ("4294967295", "4294967295"),
    ] {
        let prefix = format!("/games/steamapps/compatdata/{canonical}/pfx");
        let resolved = resolve_tool(
            &protontricks(),
            &steam(Some(raw), &prefix),
            no_lookup,
            no_lookup,
        )
        .unwrap();
        assert_eq!(
            resolved,
            ResolvedTool {
                binary_path: PROTONTRICKS.to_string(),
                tool: PrefixDepsTool::Protontricks,
                steam_app_id: Some(canonical.to_string()),
                proton_path: None,
                fallback: None,
            }
        );
    }
}

#[test]
fn s2_profile_app_id_prefers_steam_then_runtime() {
    let mut profile = GameProfile::default();
    profile.steam.app_id = "not-a-number".to_string();
    profile.runtime.steam_app_id = "570".to_string();
    let app_id = profile_steam_app_id(&profile);
    assert_eq!(app_id.as_deref(), Some("570"));
    let resolved = resolve_tool(
        &protontricks(),
        &steam(app_id.as_deref(), STEAM_PREFIX),
        no_lookup,
        no_lookup,
    )
    .unwrap();
    assert_eq!(resolved.tool, PrefixDepsTool::Protontricks);
    assert_eq!(resolved.steam_app_id.as_deref(), Some("570"));

    profile.steam.app_id = " 0440 ".to_string();
    assert_eq!(profile_steam_app_id(&profile).as_deref(), Some("440"));

    profile.steam.app_id = "0".to_string();
    profile.runtime.steam_app_id = String::new();
    assert_eq!(profile_steam_app_id(&profile), None);
}

#[test]
fn s3_protontricks_without_app_id_falls_back_to_winetricks_on_path() {
    let resolved = resolve_tool(
        &protontricks(),
        &steam(None, STEAM_PREFIX),
        || Some(WINETRICKS_ON_PATH.to_string()),
        no_lookup,
    )
    .unwrap();
    assert_eq!(
        resolved,
        ResolvedTool {
            fallback: Some(super::super::ToolFallback::ProtontricksNeedsAppId),
            ..winetricks_tool(WINETRICKS_ON_PATH)
        }
    );
}

#[test]
fn s4_protontricks_without_app_id_or_winetricks_is_rejected() {
    assert_eq!(
        resolve_tool(
            &protontricks(),
            &steam(None, STEAM_PREFIX),
            || None,
            no_lookup
        ),
        Err(ToolSelectionError::ProtontricksNeedsAppId)
    );
}

#[test]
fn s5_winetricks_without_a_steam_prefix_never_looks_up_path() {
    let resolved = resolve_tool(
        &winetricks(),
        &steam(Some("570"), "/games/custom-prefix"),
        no_lookup,
        no_lookup,
    )
    .unwrap();
    assert_eq!(resolved, winetricks_tool("/opt/tools/winetricks"));
}

// YAN-2831: a Steam app's own prefix gets protontricks when it is on PATH,
// even though winetricks was detected first.
#[test]
fn s6_steam_prefix_prefers_protontricks_over_detected_winetricks() {
    for prefix in [STEAM_PREFIX, "/games/steamapps/compatdata/570/pfx"] {
        let resolved = resolve_tool(
            &winetricks(),
            &steam(Some("570"), prefix),
            no_lookup,
            || Some("protontricks".to_string()),
        )
        .unwrap();
        assert_eq!(
            resolved,
            ResolvedTool {
                binary_path: "protontricks".to_string(),
                tool: PrefixDepsTool::Protontricks,
                steam_app_id: Some("570".to_string()),
                proton_path: None,
                fallback: None,
            }
        );
    }
    let without_protontricks = resolve_tool(
        &winetricks(),
        &steam(Some("570"), STEAM_PREFIX),
        no_lookup,
        || None,
    )
    .unwrap();
    assert_eq!(
        without_protontricks,
        winetricks_tool("/opt/tools/winetricks")
    );
}

// A Proton-run profile on a compatdata/<App ID> prefix keeps winetricks with
// its own Proton build: protontricks would use Steam's Proton for the App ID.
#[test]
fn s6b_proton_run_profile_keeps_winetricks_on_a_steam_prefix() {
    let context = ToolContext {
        steam_launch: false,
        ..steam(Some("570"), STEAM_PREFIX)
    };
    let resolved = resolve_tool(&winetricks(), &context, no_lookup, no_lookup).unwrap();
    assert_eq!(resolved, winetricks_tool("/opt/tools/winetricks"));
}

// A symlinked prefix is matched by its canonical path.
#[test]
fn s6c_canonical_prefix_path_matches_the_steam_prefix() {
    let context = ToolContext {
        canonical_prefix_path: Some("/games/steamapps/compatdata/570/pfx"),
        ..steam(Some("570"), "/home/me/Games/Example")
    };
    let resolved = resolve_tool(&protontricks(), &context, no_lookup, no_lookup).unwrap();
    assert_eq!(resolved.tool, PrefixDepsTool::Protontricks);
}

#[test]
fn s7_a_winetricks_settings_override_is_honoured_on_a_steam_prefix() {
    let mut overridden = winetricks();
    overridden.source = "settings".to_string();
    let resolved = resolve_tool(
        &overridden,
        &steam(Some("570"), STEAM_PREFIX),
        no_lookup,
        no_lookup,
    )
    .unwrap();
    assert_eq!(resolved, winetricks_tool("/opt/tools/winetricks"));
}

// YAN-2831: winetricks is never selected without the profile's Proton build.
#[test]
fn s8_winetricks_without_a_proton_build_is_refused() {
    for proton in [None, Some(""), Some("  ")] {
        let context = ToolContext {
            proton_path: proton,
            prefix_path: "/games/custom-prefix",
            ..ToolContext::default()
        };
        assert_eq!(
            resolve_tool(&winetricks(), &context, no_lookup, no_lookup),
            Err(ToolSelectionError::ProtonRequired)
        );
        assert_eq!(
            resolve_tool(
                &protontricks(),
                &context,
                || Some(WINETRICKS_ON_PATH.to_string()),
                no_lookup
            ),
            Err(ToolSelectionError::ProtonRequired)
        );
    }
}

// protontricks always targets Steam's compatdata/<App ID>, so it never runs
// for another prefix.
#[test]
fn s9_protontricks_never_targets_a_foreign_prefix() {
    let custom = steam(Some("570"), "/games/custom-prefix");
    assert_eq!(
        resolve_tool(&protontricks(), &custom, || None, no_lookup),
        Err(ToolSelectionError::ProtontricksPrefixMismatch)
    );
    let resolved = resolve_tool(
        &protontricks(),
        &custom,
        || Some(WINETRICKS_ON_PATH.to_string()),
        no_lookup,
    )
    .unwrap();
    assert_eq!(
        resolved,
        ResolvedTool {
            fallback: Some(super::super::ToolFallback::ProtontricksPrefixMismatch),
            ..winetricks_tool(WINETRICKS_ON_PATH)
        }
    );
    let other_app = steam(Some("570"), "/games/steamapps/compatdata/440");
    assert_eq!(
        resolve_tool(&protontricks(), &other_app, || None, no_lookup),
        Err(ToolSelectionError::ProtontricksPrefixMismatch)
    );
}

// The App ID is valid; the prefix is what protontricks cannot target.
#[test]
fn s9b_prefix_mismatch_is_reported_on_the_prefix_path() {
    let error =
        super::super::messages::tool_error(ToolSelectionError::ProtontricksPrefixMismatch, true);
    assert_eq!(
        error.kind(),
        crate::AppErrorKind::Validation {
            field: "prefix_path"
        }
    );
}

#[test]
fn steam_compatdata_prefix_is_matched_lexically() {
    for (prefix, matches) in [
        ("/s/steamapps/compatdata/570", true),
        ("/s/steamapps/compatdata/570/pfx", true),
        (" /s/steamapps/compatdata/570 ", true),
        ("/s/steamapps/compatdata/5700", false),
        ("/s/steamapps/compatdata/570/pfx/drive_c", false),
        ("/s/prefixes/570", false),
        ("570", false),
        ("", false),
    ] {
        assert_eq!(
            is_steam_compatdata_prefix(prefix, "570"),
            matches,
            "{prefix:?}"
        );
    }
}

#[test]
fn profile_proton_path_follows_the_launch_method() {
    let mut profile = GameProfile::default();
    profile.steam.proton_path = "/steam/proton".to_string();
    profile.runtime.proton_path = "/runtime/proton".to_string();

    profile.launch.method = "steam_applaunch".to_string();
    assert_eq!(
        profile_proton_path(&profile).as_deref(),
        Some("/steam/proton")
    );
    profile.launch.method = "proton_run".to_string();
    assert_eq!(
        profile_proton_path(&profile).as_deref(),
        Some("/runtime/proton")
    );
    profile.launch.method = "native".to_string();
    assert_eq!(profile_proton_path(&profile), None);

    profile.launch.method = "steam_applaunch".to_string();
    profile.steam.proton_path = "  ".to_string();
    assert_eq!(
        profile_proton_path(&profile),
        None,
        "no cross-method fallback"
    );
}

#[test]
fn missing_tool_is_not_found() {
    assert_eq!(
        resolve_tool(
            &detection(None, None),
            &steam(Some("570"), STEAM_PREFIX),
            || Some(WINETRICKS_ON_PATH.to_string()),
            no_lookup
        ),
        Err(ToolSelectionError::NotFound)
    );
    let mut found_without_path = protontricks();
    found_without_path.binary_path = None;
    assert_eq!(
        resolve_tool(
            &found_without_path,
            &steam(Some("570"), STEAM_PREFIX),
            || None,
            no_lookup
        ),
        Err(ToolSelectionError::NotFound)
    );
}

#[test]
fn missing_tool_type_falls_back_to_the_binary_name() {
    let context = steam(Some("570"), STEAM_PREFIX);
    let unnamed = detection(Some(PROTONTRICKS), None);
    let resolved = resolve_tool(&unnamed, &context, || None, no_lookup).unwrap();
    assert_eq!(resolved.tool, PrefixDepsTool::Protontricks);

    let other = detection(Some("/opt/tools/tricks"), None);
    let resolved = resolve_tool(&other, &context, no_lookup, || None).unwrap();
    assert_eq!(resolved.tool, PrefixDepsTool::Winetricks);
    assert_eq!(resolved.steam_app_id, None);
}

#[tokio::test]
async fn detect_binary_asks_the_probe_with_the_settings_override_path() {
    use std::sync::Arc;

    use super::fakes::FakeProbe;
    use super::helpers::Harness;
    use crate::jobs::JobRegistry;

    let harness = Harness::new();
    let mut settings = harness.settings.load().unwrap();
    settings.protontricks_binary_path = "/custom/protontricks".to_string();
    harness.settings.save(&settings).unwrap();
    let probe = Arc::new(FakeProbe::found(
        PROTONTRICKS,
        PrefixDepsTool::Protontricks,
        None,
    ));
    let service = harness.service_with(
        JobRegistry::default(),
        Arc::new(super::super::seams::MetadataJournalStore(
            harness.metadata.clone(),
        )),
        harness.restorer(),
        Arc::new(super::fakes::FakeInUse::new(false, &harness.prefix)),
        probe.clone(),
    );

    let detected = service.detect_binary().await.unwrap();

    assert_eq!(detected.binary_path.as_deref(), Some(PROTONTRICKS));
    assert_eq!(
        *probe.settings_paths.lock().unwrap(),
        vec!["/custom/protontricks".to_string()]
    );
}
