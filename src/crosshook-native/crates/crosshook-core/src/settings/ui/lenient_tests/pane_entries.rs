//! Lenient `[ui.panes]` parsing: clamps, drops and the warnings each path logs.

use super::*;

/// Parses `[ui]` + `body` (table headers must spell `[ui.panes.<id>]`) and returns the settings with the warnings logged meanwhile.
fn parse_with_logs(body: &str) -> (AppSettingsData, String) {
    with_logs(|| parse_ui_unlocked(body))
}

/// Runs `f` with a capturing subscriber (debug level and up) and returns its result with the log.
fn with_logs<T>(f: impl FnOnce() -> T) -> (T, String) {
    let buffer = SharedLogBuffer::default();
    let _guard = WARNING_PARSE_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let subscriber = tracing_subscriber::fmt()
        .without_time()
        .with_ansi(false)
        .with_max_level(tracing::Level::DEBUG)
        .with_writer(buffer.clone())
        .finish();
    let dispatcher = tracing::Dispatch::new(subscriber);
    let value = tracing::dispatcher::with_default(&dispatcher, || {
        tracing::callsite::rebuild_interest_cache();
        f()
    });
    let bytes = buffer.0.lock().expect("log buffer mutex poisoned").clone();
    (value, String::from_utf8_lossy(&bytes).into_owned())
}

fn pane(size: u32, collapsed: bool) -> PanePrefs {
    PanePrefs::new(size, collapsed)
}

#[test]
fn missing_panes_table_reads_as_empty_without_warnings() {
    let (settings, logs) = parse_with_logs("density = \"compact\"");
    assert!(settings.ui.panes.is_empty());
    assert!(!logs.contains("panes"), "logs: {logs}");
}

#[test]
fn valid_entries_load_and_collapsed_defaults_to_false() {
    let (settings, logs) = parse_with_logs(
        r#"
[ui.panes."library.detail"]
size = 360
collapsed = true
[ui.panes.log]
size = 120
"#,
    );
    assert_eq!(settings.ui.panes["library.detail"], pane(360, true));
    assert_eq!(settings.ui.panes["log"], pane(120, false));
    assert!(!logs.contains("WARN"), "logs: {logs}");
}

#[test]
fn non_table_panes_warns_and_reads_as_empty() {
    let (settings, logs) = parse_with_logs("panes = 3");
    assert!(settings.ui.panes.is_empty());
    assert!(logs.contains("key=\"panes\""), "logs: {logs}");
    assert!(logs.contains("invalid_type"), "logs: {logs}");
}

#[test]
fn out_of_range_sizes_clamp_with_a_warning_naming_the_pane() {
    let (settings, logs) = parse_with_logs(
        r#"
[ui.panes.tiny]
size = -40
[ui.panes.huge]
size = 99999999
"#,
    );
    assert_eq!(settings.ui.panes["tiny"], pane(UI_PANE_SIZE_MIN, false));
    assert_eq!(settings.ui.panes["huge"], pane(UI_PANE_SIZE_MAX, false));
    assert_eq!(logs.matches("out_of_range").count(), 2, "logs: {logs}");
    assert!(logs.contains("pane=\"tiny\""), "logs: {logs}");
    assert!(logs.contains("pane=\"huge\""), "logs: {logs}");
    assert!(!logs.contains("99999999"), "logs: {logs}");
}

#[test]
fn malformed_entries_are_dropped_with_warnings_and_keep_their_neighbours() {
    let (settings, logs) = parse_with_logs(
        r#"
panes = { "Bad Id" = { size = 100 }, "not-a-table" = 5, "no-size" = { collapsed = true }, "float-size" = { size = 1.5 }, "ok" = { size = 300 } }
"#,
    );
    assert_eq!(settings.ui.panes.len(), 1, "{:?}", settings.ui.panes);
    assert_eq!(settings.ui.panes["ok"], pane(300, false));
    for reason in ["invalid_id", "invalid_type", "missing_size", "invalid_size"] {
        assert!(logs.contains(reason), "missing {reason}; logs: {logs}");
    }
    assert!(!logs.contains("Bad Id"), "logged an invalid id: {logs}");
    assert!(logs.contains("pane=\"no-size\""), "logs: {logs}");
}

#[test]
fn invalid_collapsed_reads_false_and_unknown_entry_keys_are_kept_for_later_builds() {
    let (settings, logs) = parse_with_logs(
        r#"
[ui.panes.editor]
size = 240
collapsed = "SECRET-VALUE"
future = "SECRET-FUTURE"
"#,
    );
    let editor = &settings.ui.panes["editor"];
    assert_eq!((editor.size, editor.collapsed), (240, false));
    assert_eq!(editor.extra.len(), 1);
    assert!(logs.contains("invalid_collapsed"), "logs: {logs}");
    assert!(
        !logs.contains("unknown_keys"),
        "warned about kept keys: {logs}"
    );
    assert!(!logs.contains("SECRET"), "logged a value: {logs}");
    assert!(
        !format!("{editor:?}").contains("SECRET"),
        "Debug leaked a value"
    );
    // The unknown key is written back after `size` and `collapsed`, and survives a second load.
    let saved = toml::to_string_pretty(&settings).expect("serialize");
    assert!(saved.contains("future = \"SECRET-FUTURE\""), "{saved}");
    let reloaded: AppSettingsData = toml::from_str(&saved).expect("reload");
    assert_eq!(reloaded.ui.panes["editor"], *editor);
}

#[test]
fn unknown_entry_keys_are_logged_at_debug_level_only() {
    let (_, logs) = parse_with_logs("[ui.panes.editor]\nsize = 240\nfuture = 1\n");
    assert!(logs.contains("DEBUG"), "logs: {logs}");
    assert!(logs.contains("unknown=1"), "logs: {logs}");
    assert!(!logs.contains("WARN"), "logs: {logs}");
}

#[test]
fn entries_over_the_cap_are_dropped_with_one_warning() {
    let body: String = (0..UI_PANES_MAX + 2)
        .map(|n| format!("[ui.panes.pane-{n:03}]\nsize = 100\n"))
        .collect();
    let (settings, logs) = parse_with_logs(&body);
    assert_eq!(settings.ui.panes.len(), UI_PANES_MAX);
    assert!(settings.ui.panes.contains_key("pane-000"));
    assert_eq!(logs.matches("too_many_entries").count(), 1, "logs: {logs}");
    assert!(logs.contains("dropped=2"), "logs: {logs}");
}

#[test]
fn normalize_warns_when_it_drops_panes_over_the_cap() {
    let mut ui = UiSettings::default();
    for n in 0..UI_PANES_MAX + 3 {
        ui.panes.insert(format!("pane-{n:03}"), pane(100, false));
    }
    let (changed, logs) = with_logs(|| ui.normalize());
    assert!(changed);
    assert_eq!(ui.panes.len(), UI_PANES_MAX);
    assert_eq!(logs.matches("too_many_entries").count(), 1, "logs: {logs}");
    assert!(logs.contains("dropped=3"), "logs: {logs}");
    assert!(!logs.contains("pane-0"), "logged an id: {logs}");

    let (changed, logs) = with_logs(|| ui.normalize());
    assert!(!changed);
    assert!(!logs.contains("too_many_entries"), "logs: {logs}");
}
