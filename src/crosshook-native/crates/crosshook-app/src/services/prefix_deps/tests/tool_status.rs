//! YAN-2844 / YAN-2845: the repair status names the tool a check or install
//! from the requesting profile runs with (the same selection), and why it is
//! not the tool Settings named.

use std::fs;
use std::sync::Arc;

use crosshook_core::launch::{METHOD_PROTON_RUN, METHOD_STEAM_APPLAUNCH};
use crosshook_core::prefix_deps::PrefixDepsTool;
use crosshook_core::profile::GameProfile;

use super::super::seams::MetadataJournalStore;
use super::super::{
    DependencyToolStatus, PrefixDepsService, ToolFallback, MSG_NO_TOOL_CHECK,
    MSG_SETTINGS_PATH_UNUSABLE,
};
use super::fakes::{detection, FakeInUse, FakeProbe};
use super::helpers::{read_calls, set_mode, Harness, PROFILE};
use crate::jobs::JobRegistry;

const PROTONTRICKS: &str = "/opt/tools/protontricks";

fn service(h: &Harness, probe: FakeProbe) -> PrefixDepsService {
    h.service_with(
        JobRegistry::default(),
        Arc::new(MetadataJournalStore(h.metadata.clone())),
        h.restorer(),
        Arc::new(FakeInUse::new(false, &h.prefix)),
        Arc::new(probe),
    )
}

fn set_settings_tool(h: &Harness, path: &str) {
    let mut settings = h.settings.load().unwrap();
    settings.protontricks_binary_path = path.to_string();
    h.settings.save(&settings).unwrap();
}

/// A winetricks stand-in whose `list-installed` lists `dotnet48`.
fn list_tool(h: &Harness) -> String {
    let script = h.dir.path().join("list-tricks");
    fs::write(
        &script,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\necho dotnet48\n",
            h.calls.display()
        ),
    )
    .unwrap();
    set_mode(&script, 0o755);
    script.to_string_lossy().into_owned()
}

async fn tool_status(service: &PrefixDepsService, prefix: &str) -> Option<DependencyToolStatus> {
    service
        .repair_status_for(prefix.to_string(), Some(PROFILE.to_string()))
        .await
        .unwrap()
        .dependency_tool
}

// YAN-2844: protontricks set in Settings on a non-Steam prefix falls back to
// winetricks; the status says so, and the check really runs winetricks.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_settings_protontricks_fallback_is_reported_and_is_what_runs() {
    let h = Harness::with_profile(|proton| {
        let mut profile = GameProfile::default();
        profile.launch.method = METHOD_PROTON_RUN.to_string();
        profile.runtime.proton_path = proton.to_string();
        profile.runtime.steam_app_id = "570".to_string();
        profile
    });
    set_settings_tool(&h, PROTONTRICKS);
    let winetricks = list_tool(&h);
    let service = service(
        &h,
        FakeProbe::found(PROTONTRICKS, PrefixDepsTool::Protontricks, Some(winetricks)),
    );

    let status = tool_status(&service, &h.prefix).await.expect("tool status");

    assert_eq!(status.tool, Some(PrefixDepsTool::Winetricks));
    assert!(!status.from_settings, "the Settings tool does not run");
    assert_eq!(
        status.fallback,
        Some(ToolFallback::ProtontricksPrefixMismatch)
    );
    let message = status.message.expect("the fallback is explained");
    assert!(message.contains("set in Settings"), "{message}");
    assert!(message.contains("winetricks runs"), "{message}");
    assert!(!message.contains('/'), "no paths: {message}");

    service
        .check(
            PROFILE.to_string(),
            h.prefix.clone(),
            vec!["dotnet48".into()],
        )
        .await
        .unwrap();
    assert_eq!(read_calls(&h.calls), vec!["list-installed"]);
}

// YAN-2845: a Steam-launched profile on its own compatdata prefix runs
// protontricks although detection found winetricks first.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_steam_profile_on_its_compatdata_prefix_reports_protontricks() {
    let h = Harness::with_profile(|proton| {
        let mut profile = GameProfile::default();
        profile.launch.method = METHOD_STEAM_APPLAUNCH.to_string();
        profile.steam.app_id = "570".to_string();
        profile.steam.proton_path = proton.to_string();
        profile
    });
    let pfx = h.dir.path().join("steamapps/compatdata/570/pfx");
    fs::create_dir_all(&pfx).unwrap();
    let mut probe = FakeProbe::winetricks("/usr/bin/winetricks");
    probe.detection.source = "path".to_string();
    probe.protontricks = Some(PROTONTRICKS.to_string());
    let service = service(&h, probe);

    let status = tool_status(&service, &pfx.to_string_lossy())
        .await
        .expect("tool status");

    assert_eq!(
        status,
        DependencyToolStatus {
            tool: Some(PrefixDepsTool::Protontricks),
            from_settings: false,
            fallback: None,
            message: None,
        }
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_settings_tool_that_runs_is_reported_as_from_settings() {
    let h = Harness::new();
    set_settings_tool(&h, "/opt/tools/winetricks");
    let service = service(&h, FakeProbe::winetricks("/opt/tools/winetricks"));

    let status = tool_status(&service, &h.prefix).await.expect("tool status");

    assert_eq!(status.tool, Some(PrefixDepsTool::Winetricks));
    assert!(status.from_settings);
    assert_eq!(status.fallback, None);
    assert_eq!(status.message, None);
}

// An unusable Settings path is skipped by detection; that is reported too.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unusable_settings_path_is_reported() {
    let h = Harness::new();
    set_settings_tool(&h, "/missing/winetricks");
    let mut probe = FakeProbe::winetricks("winetricks");
    probe.detection.source = "path".to_string();
    let service = service(&h, probe);

    let status = tool_status(&service, &h.prefix).await.expect("tool status");

    assert_eq!(status.tool, Some(PrefixDepsTool::Winetricks));
    assert!(!status.from_settings);
    assert_eq!(status.fallback, Some(ToolFallback::SettingsPathUnusable));
    assert_eq!(status.message.as_deref(), Some(MSG_SETTINGS_PATH_UNUSABLE));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_tool_is_reported_with_the_check_text() {
    let h = Harness::new();
    let service = service(&h, FakeProbe::none());

    let status = tool_status(&service, &h.prefix).await.expect("tool status");

    assert_eq!(status.tool, None);
    assert_eq!(status.message.as_deref(), Some(MSG_NO_TOOL_CHECK));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_status_without_a_requesting_profile_names_no_tool() {
    let h = Harness::new();
    let probe = FakeProbe {
        detection: detection(
            Some("/opt/tools/winetricks"),
            Some(PrefixDepsTool::Winetricks),
        ),
        ..FakeProbe::none()
    };
    let service = service(&h, probe);

    let status = service.repair_status(h.prefix.clone()).await.unwrap();

    assert_eq!(status.dependency_tool, None);
}

// An unusable Settings path with no tool on PATH reports only the no-tool
// text, not "uses the tool it found on PATH".
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unusable_settings_path_without_any_tool_reports_no_tool() {
    let h = Harness::new();
    set_settings_tool(&h, "/missing/winetricks");
    let service = service(&h, FakeProbe::none());

    let status = tool_status(&service, &h.prefix).await.expect("tool status");

    assert_eq!(status.tool, None);
    assert_eq!(status.fallback, None);
    assert_eq!(status.message.as_deref(), Some(MSG_NO_TOOL_CHECK));
}
