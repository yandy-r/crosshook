//! M1-03 ordering contract, extended to `crosshook-ui` (YAN-880): Phase A
//! (with the renderer policy) and Phase B complete before gpui's event loop
//! starts, and every renderer environment write happens single-threaded
//! inside the env-policy step.
//!
//! `harness = false`: the scenario runs in a re-executed child, so no libtest
//! thread exists when Phase A mutates the environment.
//!
//! The same child then drives the async bridge (YAN-814) against the real
//! bootstrapped app, with its main thread marked as gpui's foreground thread,
//! and quits with layout and pane saves still pending: `Started::finish`
//! must write them to `settings.toml` (YAN-2713).

// The test driver prepares fixtures with std::fs and awaits bridge futures
// with block_on on a thread that is not a UI thread.
#![allow(clippy::disallowed_methods)]

use std::process::Command;

use crosshook_core::platform::trace::{self, TraceEvent};
use crosshook_ui::bridge::{
    self, AppLibrary, LibraryPort, PaneState, Session, StartOptions, StartupJob,
    BOOTSTRAP_DONE_MARK, EVENT_LOOP_MARK, PLATFORM_DONE_MARK,
};
use crosshook_ui::platform::cli::CliArgs;
use crosshook_ui::shell::LayoutPrefs;

const TEST_NAME: &str = "bootstrap_ordering";
const SCENARIO_FLAG: &str = "--ui-ordering-scenario";

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some(SCENARIO_FLAG) {
        child().unwrap_or_else(|error| panic!("crosshook-ui bootstrap ordering: {error}"));
        return;
    }
    // libtest flags whose value is a separate argument, not a test filter.
    const VALUE_FLAGS: [&str; 8] = [
        "--test-threads",
        "--format",
        "--color",
        "--logfile",
        "--skip",
        "--report-time",
        "--shuffle-seed",
        "-Z",
    ];
    let mut filters: Vec<&String> = Vec::new();
    let mut rest = args.iter().skip(1);
    while let Some(arg) = rest.next() {
        if VALUE_FLAGS.contains(&arg.as_str()) {
            rest.next();
        } else if !arg.starts_with('-') {
            filters.push(arg);
        }
    }
    let selected = filters.is_empty() || filters.iter().any(|f| TEST_NAME.contains(f.as_str()));
    if args.iter().any(|a| a == "--list") {
        if selected {
            println!("{TEST_NAME}: test");
        }
        return;
    }
    if !selected || args.iter().any(|a| a == "--ignored") {
        return;
    }
    let status = Command::new(std::env::current_exe().unwrap())
        .arg(SCENARIO_FLAG)
        .status()
        .unwrap();
    assert!(status.success(), "crosshook-ui ordering scenario failed");
    println!("crosshook-ui bootstrap ordering: passed");
}

fn child() -> Result<(), String> {
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let home = root.path().join("home");
    let runtime = root.path().join("runtime");
    let config = home.join("config");
    let data = home.join("data");
    for dir in [&home, &config.join("crosshook"), &data] {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::create_dir(&runtime).map_err(|e| e.to_string())?;
    std::fs::set_permissions(
        &runtime,
        std::os::unix::fs::PermissionsExt::from_mode(0o700),
    )
    .map_err(|e| e.to_string())?;
    std::fs::write(
        config.join("crosshook/settings.toml"),
        "[ui]\nrenderer = \"gl\"\ngpu_device = \"0x2D18\"\n",
    )
    .map_err(|e| e.to_string())?;
    // SAFETY: harness=false child; no runtime or other thread exists yet.
    unsafe {
        std::env::set_var("HOME", &home);
        std::env::set_var("XDG_RUNTIME_DIR", &runtime);
        std::env::set_var("XDG_CONFIG_HOME", &config);
        std::env::set_var("XDG_DATA_HOME", &data);
        std::env::set_var(
            "DBUS_SESSION_BUS_ADDRESS",
            format!("unix:path={}", root.path().join("no-bus").display()),
        );
        for key in [
            "FLATPAK_ID",
            "CROSSHOOK_RENDERER",
            "VK_DRIVER_FILES",
            "VK_ICD_FILENAMES",
            "ZED_DEVICE_ID",
            "CROSSHOOK_INSTANCE_HANDOFF",
        ] {
            std::env::remove_var(key);
        }
    }

    trace::reset();
    let (started, ()) = bridge::start(
        &CliArgs::default(),
        StartOptions::isolated(config.join("crosshook"), data.join("crosshook")),
        || (),
    )
    .map_err(|e| format!("start failed: {e:?}"))?;
    // The first thing `app::run` does inside `Application::run`.
    bridge::mark_event_loop_begin();
    let events = trace::take();

    let plan = started.session().plan().clone();
    if plan.renderer.as_str() != "gl" || plan.source.as_str() != "settings" {
        return Err(format!("settings renderer not applied: {plan:?}"));
    }
    for (key, want) in [
        ("VK_ICD_FILENAMES", "/dev/null"),
        ("ZED_DEVICE_ID", "0x2d18"),
    ] {
        if std::env::var(key).as_deref() != Ok(want) {
            return Err(format!("{key} is not {want}"));
        }
    }
    check_order(&events)?;
    check_bridge(started.session())?;
    queue_unsaved_prefs(started.session());
    // Views keep `Session` clones (and with them the writers) alive while
    // quitting, so the writers' flush-on-drop cannot be what saves the prefs.
    let held_by_views = started.session().clone();
    let finished = started.finish();
    drop(held_by_views);
    if !finished {
        return Err("shutdown did not finish its jobs in time".into());
    }
    check_prefs_saved(&config.join("crosshook/settings.toml"))
}

const QUIT_LAYOUT: LayoutPrefs = LayoutPrefs {
    sidebar_collapsed: true,
    inspector_width: 404,
    console_drawer_height: 242,
};
const QUIT_PANE_ID: &str = "quit.split";
const QUIT_PANE: PaneState = PaneState {
    size: 321,
    collapsed: true,
};

/// Saves made right before quitting: the pane save is well inside its
/// 300 ms debounce window when `finish` runs.
fn queue_unsaved_prefs(session: &Session) {
    session.layout_writer().save(QUIT_LAYOUT);
    session.pane_writer().save(QUIT_PANE_ID, QUIT_PANE);
}

/// After `finish`, the file holds both saves and the earlier keys.
fn check_prefs_saved(path: &std::path::Path) -> Result<(), String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let file: toml::Table = toml::from_str(&text).map_err(|e| e.to_string())?;
    let ui = file
        .get("ui")
        .and_then(toml::Value::as_table)
        .ok_or("settings.toml has no [ui] table after quit")?;
    let int = |key: &str| ui.get(key).and_then(toml::Value::as_integer);
    if ui.get("sidebar_collapsed").and_then(toml::Value::as_bool) != Some(true)
        || int("inspector_width") != Some(404)
        || int("console_drawer_height") != Some(242)
    {
        return Err(format!("layout saved before quit was lost: {ui:?}"));
    }
    let pane = ui
        .get("panes")
        .and_then(|panes| panes.get(QUIT_PANE_ID))
        .ok_or_else(|| format!("pane saved before quit was lost: {ui:?}"))?;
    if pane.get("size").and_then(toml::Value::as_integer) != Some(321)
        || pane.get("collapsed").and_then(toml::Value::as_bool) != Some(true)
    {
        return Err(format!("pane saved before quit has wrong values: {pane:?}"));
    }
    if ui.get("renderer").and_then(toml::Value::as_str) != Some("gl") {
        return Err(format!("quit flush dropped existing [ui] keys: {ui:?}"));
    }
    Ok(())
}

/// Bridge calls resolve with app data, and the work ran on the app runtime:
/// the main thread is marked as the UI thread, so a call that ran here would
/// panic in `assert_off_ui_thread`.
fn check_bridge(session: &Session) -> Result<(), String> {
    bridge::runtime::mark_ui_thread();
    let probe = tokio::runtime::Builder::new_current_thread()
        .build()
        .map_err(|e| e.to_string())?;
    let library = AppLibrary::new(session.clone());
    let cards = probe
        .block_on(library.load_profiles())
        .map_err(|e| format!("load_profiles: {e}"))?;
    if !cards.is_empty() {
        return Err(format!("isolated store has profiles: {cards:?}"));
    }
    if probe
        .block_on(library.set_favorite("../bad".into(), true))
        .is_ok()
    {
        return Err("an invalid profile name was accepted".into());
    }
    let (sessions, _) = probe
        .block_on(library.running_sessions())
        .map_err(|e| format!("running_sessions: {e}"))?;
    if !sessions.is_empty() {
        return Err("sessions running in an isolated app".into());
    }
    let snapshot = probe
        .block_on(session.startup_snapshot())
        .map_err(|e| format!("startup_snapshot: {e}"))?;
    if snapshot.phase(StartupJob::Health).is_none() {
        return Err(format!("startup snapshot without jobs: {snapshot:?}"));
    }
    if probe
        .block_on(session.job_stream("no-such-job".into()))
        .is_ok()
    {
        return Err("an unknown job id was attached".into());
    }
    Ok(())
}

fn position(events: &[TraceEvent], name: &str) -> Result<usize, String> {
    events
        .iter()
        .position(|e| matches!(e, TraceEvent::Mark(m) if m == name))
        .ok_or_else(|| format!("missing mark {name}"))
}

fn check_order(events: &[TraceEvent]) -> Result<(), String> {
    let policy_begin = position(events, "env_policy:begin")?;
    let policy_end = position(events, "env_policy:end")?;
    let pre_done = position(events, "pre:done")?;
    let platform_done = position(events, PLATFORM_DONE_MARK)?;
    let boot_done = position(events, BOOTSTRAP_DONE_MARK)?;
    let event_loop = position(events, EVENT_LOOP_MARK)?;
    if !(policy_end < pre_done
        && pre_done < platform_done
        && platform_done < boot_done
        && boot_done < event_loop)
    {
        return Err(format!("marks out of order: {events:?}"));
    }
    let renderer_writes: Vec<(usize, Option<u32>)> = events
        .iter()
        .enumerate()
        .filter_map(|(i, e)| match e {
            TraceEvent::EnvMutation { key, threads }
                if ["VK_DRIVER_FILES", "VK_ICD_FILENAMES", "ZED_DEVICE_ID"]
                    .contains(&key.as_str()) =>
            {
                Some((i, *threads))
            }
            _ => None,
        })
        .collect();
    if renderer_writes.len() != 3 {
        return Err(format!("expected 3 renderer writes: {events:?}"));
    }
    for (index, threads) in renderer_writes {
        if index < policy_begin || index > policy_end {
            return Err("renderer env written outside the env-policy step".into());
        }
        if threads != Some(1) {
            return Err(format!("renderer env written with {threads:?} threads"));
        }
    }
    Ok(())
}
