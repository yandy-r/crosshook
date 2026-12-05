//! `settings_save` payload boundary (YAN-1005): unknown client fields,
//! including JSON `null`, are ignored and never reach `settings.toml`, and
//! the on-disk unknown keys survive the save.

use serde_json::{json, Value};
use tempfile::tempdir;

use super::tests::{make_save_request, service_in};
use super::SettingsSaveRequest;

const ON_DISK: &str = r#"future_top = 2026-10-08T12:30:00Z
offline_mode = false
protonup_auto_suggest = false

[ui]
future_ui_key = { nested = [1, 2] }

[ui.panes.log]
size = 120
collapsed = false
future_pane = "kept"

[config_history]
max_revisions = 20
future_history = { nested = true }
"#;

fn request_with(patch: Value) -> Value {
    let mut body = serde_json::to_value(make_save_request()).expect("fixture must serialize");
    let map = body.as_object_mut().expect("request body is an object");
    for (key, value) in patch.as_object().expect("patch is an object") {
        map.insert(key.clone(), value.clone());
    }
    body
}

#[tokio::test]
async fn unknown_and_null_client_fields_are_ignored_and_disk_extras_survive() {
    let temp = tempdir().unwrap();
    std::fs::write(temp.path().join("settings.toml"), ON_DISK).unwrap();
    let (service, store) = service_in(temp.path(), temp.path().join("profiles"));

    let request: SettingsSaveRequest = serde_json::from_value(request_with(json!({
        "offline_mode": true,
        "future_null": null,
        "future_object": { "nested": "client-secret" },
        "extra": { "injected": true },
        "ui": null,
        "steamgriddb_api_key": null,
        "protonup_auto_suggest": null,
        "config_history": { "max_revisions": 7 },
    })))
    .expect("unknown fields, including null ones, are ignored");
    let saved = service.save_request(request).await.unwrap();

    assert!(saved.offline_mode, "known fields still apply");
    assert!(
        !saved.protonup_auto_suggest,
        "a plain optional field sent as null keeps the stored value"
    );
    assert_eq!(saved.config_history.max_revisions, 7);
    let on_disk = std::fs::read_to_string(store.settings_path()).unwrap();
    for kept in [
        "future_top = 2026-10-08T12:30:00Z",
        "future_ui_key",
        "future_pane = \"kept\"",
        "future_history",
    ] {
        assert!(on_disk.contains(kept), "{kept} must survive: {on_disk}");
    }
    for dropped in ["future_null", "future_object", "client-secret", "injected"] {
        assert!(!on_disk.contains(dropped), "{dropped} must not be written");
    }
}

/// Current behavior, recorded rather than changed: a known non-optional
/// field sent as `null`, or a `null` inside the typed `config_history`
/// object (whose unknown keys are TOML values, which have no null), rejects
/// the whole request. The Classic form never sends either shape.
#[test]
fn null_for_required_or_nested_typed_fields_rejects_the_request() {
    for patch in [
        json!({ "offline_mode": null }),
        json!({ "community_taps": null }),
        json!({ "config_history": { "max_revisions": 7, "future": null } }),
    ] {
        let parsed = serde_json::from_value::<SettingsSaveRequest>(request_with(patch.clone()));
        assert!(parsed.is_err(), "{patch} must be rejected");
    }
}
