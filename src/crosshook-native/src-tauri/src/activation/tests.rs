use crosshook_app::instance_lock::APP_ID;

/// With `app.enableGTKAppId` on, tao would register a GApplication that owns
/// `dev.crosshook.CrossHook` and exports its own `org.freedesktop.Application`,
/// competing with the single-instance bus name. Keep it off (D22).
#[test]
fn gtk_app_id_stays_disabled_and_identifier_matches_bus_name() {
    let config: serde_json::Value =
        serde_json::from_str(include_str!("../../tauri.conf.json")).expect("valid tauri.conf.json");
    let enable = &config["app"]["enableGTKAppId"];
    assert!(
        enable.is_null() || enable == &serde_json::Value::Bool(false),
        "app.enableGTKAppId must stay absent or false, found {enable}"
    );
    assert_eq!(config["identifier"], APP_ID);
}
