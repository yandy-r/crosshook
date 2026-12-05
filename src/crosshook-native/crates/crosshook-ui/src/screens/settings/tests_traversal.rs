//! Keyboard and controller traversal inside the Settings page (M3-06): the
//! section nav by arrows/D-pad and Enter/A, then Tab through every control of
//! the section bodies (selects and text inputs included), and the accessible
//! names on the nav and the General and Appearance bodies.

use std::collections::HashMap;

use crosshook_view_model::settings::SettingsSection;
use crosshook_widgets::a11y::snapshot;
use crosshook_widgets::focus::Dir;
use gpui::{Entity, TestAppContext, VisualTestContext};
use gpui_kit::test::TestWindowExt as _;

use super::nav_focus_id;
use super::tests::{open, page};
use super::tests_sections::open_page_with;
use crate::input::gamepad::GamepadIntent;
use crate::shell::Shell;

/// General's controls in Tab order (no setup wizard or nag board in the test host).
const GENERAL: &[&str] = &[
    "settings.general.auto-load",
    "settings.general.proton-path",
    "settings.general.launch-method",
    "settings.general.trainer-mode",
    "settings.general.preset-id",
];

/// Appearance's controls in Tab order.
const APPEARANCE: &[&str] = &[
    "settings.appearance.scale",
    "settings.appearance.density",
    "settings.appearance.renderer",
    "settings.appearance.log-filter",
    "settings.appearance.console-expanded",
    "settings.appearance.recent-limit",
    "settings.appearance.refresh-recent",
    "settings.appearance.clear-recent",
    "settings.appearance.reset-layout",
];

fn focused(view: &Entity<Shell>, cx: &mut VisualTestContext) -> Option<String> {
    view.read_with(cx, |shell, _| {
        shell
            .focus()
            .zones()
            .focused()
            .map(|id| id.as_str().to_owned())
    })
}

fn section(view: &Entity<Shell>, cx: &mut VisualTestContext) -> SettingsSection {
    page(view, cx).read_with(cx, |s, _| s.view_model().section())
}

pub(super) fn focus(view: &Entity<Shell>, cx: &mut VisualTestContext, id: &str) {
    let id = crosshook_widgets::focus::FocusId::from(id.to_owned());
    let done = view.update_in(cx, |shell, window, cx| shell.focus_control(&id, window, cx));
    assert!(done, "could not focus {id}");
    cx.run_until_parked();
}

fn key(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
}

fn pad(cx: &mut VisualTestContext, intent: GamepadIntent) {
    // A test window starts inactive: the user focuses it before using the controller.
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    cx.update(|window, cx| Shell::handle_gamepad(intent, window, cx));
    cx.run_until_parked();
}

/// Presses Tab from the focused control `steps` times; every id reached, in order.
pub(super) fn tab_walk(
    view: &Entity<Shell>,
    cx: &mut VisualTestContext,
    steps: usize,
) -> Vec<String> {
    let mut reached: Vec<String> = focused(view, cx).into_iter().collect();
    for _ in 0..steps {
        key(cx, "tab");
        if let Some(id) = focused(view, cx) {
            reached.push(id);
        }
    }
    reached
}

/// Asserts `expected` occurs in `reached`, in this order.
fn assert_in_order(reached: &[String], expected: &[&str]) {
    let mut from = 0;
    for control in expected {
        let at = reached[from..]
            .iter()
            .position(|id| id == control)
            .unwrap_or_else(|| panic!("{control} not reached in order: {reached:?}"));
        from += at + 1;
    }
}

fn assert_section_tab_order(
    view: &Entity<Shell>,
    cx: &mut VisualTestContext,
    section: SettingsSection,
    prefix: &str,
    expected: &[&str],
) {
    // Starting at the last nav entry gives the section the very next Tab.
    focus(view, cx, &nav_focus_id(SettingsSection::DiagnosticExport));
    let reached = tab_walk(view, cx, expected.len());
    assert_eq!(&reached[1..], expected, "{section:?}");
    key(cx, "tab");
    let next = focused(view, cx).expect("Tab keeps focus in the shell");
    assert!(
        !next.starts_with(prefix),
        "extra {section:?} Tab stop: {next}"
    );
}

#[gpui::test]
fn tab_walks_runner(cx: &mut TestAppContext) {
    let section = SettingsSection::Runner;
    let (view, cx, _) = open(cx, section);
    assert_section_tab_order(
        &view,
        cx,
        section,
        "settings.runner.",
        &["settings.runner.preference"],
    );
}

#[gpui::test]
fn tab_walks_proton_manager(cx: &mut TestAppContext) {
    let section = SettingsSection::ProtonDefaults;
    let (view, cx, _) = open(cx, section);
    assert_section_tab_order(
        &view,
        cx,
        section,
        "settings.proton.",
        &[
            "settings.proton.provider",
            "settings.proton.install-root",
            "settings.proton.prereleases",
            "settings.proton.auto-suggest",
            "settings.proton.binary-path",
        ],
    );
}

#[gpui::test]
fn tab_walks_accessibility(cx: &mut TestAppContext) {
    let section = SettingsSection::Accessibility;
    let (view, cx, _) = open(cx, section);
    assert_section_tab_order(
        &view,
        cx,
        section,
        "settings.accessibility.",
        &[
            "settings.accessibility.contrast",
            "settings.accessibility.motion",
            "settings.accessibility.controller",
        ],
    );
}

#[gpui::test]
fn tab_walks_prefix_dependencies(cx: &mut TestAppContext) {
    let section = SettingsSection::PrefixDeps;
    let (view, cx, _) = open(cx, section);
    assert_section_tab_order(
        &view,
        cx,
        section,
        "settings.prefix-deps.",
        &[
            "settings.prefix-deps.binary-path",
            "settings.prefix-deps.browse",
            "settings.prefix-deps.auto-install",
        ],
    );
}

#[gpui::test]
fn tab_walks_profiles(cx: &mut TestAppContext) {
    let section = SettingsSection::Profiles;
    let (view, cx, _) = open(cx, section);
    assert_section_tab_order(
        &view,
        cx,
        section,
        "settings.profiles.",
        &[
            "settings.profiles.directory",
            "settings.profiles.browse",
            "settings.profiles.history-limit",
        ],
    );
}

#[gpui::test]
fn tab_walks_steamgriddb(cx: &mut TestAppContext) {
    let section = SettingsSection::SteamGridDb;
    let (view, cx, _, _) = open_page_with(cx, section, |log| {
        log.snapshot.has_steamgriddb_key = true;
    });
    // With a stored key and a replacement typed, both Save and Clear are available.
    focus(&view, cx, "settings.steamgriddb.key");
    cx.simulate_input("fixture-replacement");
    cx.run_until_parked();
    assert_section_tab_order(
        &view,
        cx,
        section,
        "settings.steamgriddb.",
        &[
            "settings.steamgriddb.key",
            "settings.steamgriddb.key.reveal",
            "settings.steamgriddb.save",
            "settings.steamgriddb.clear",
            "settings.steamgriddb.get-key",
        ],
    );
}

/// Each recorded node's key and accessible name in the frame drawn now.
pub(super) fn names(cx: &mut VisualTestContext) -> HashMap<String, String> {
    cx.run_until_parked();
    cx.update(|window, cx| {
        snapshot::clear(cx);
        window.render_frame(cx);
    });
    let (update, keys) = cx.update(|_, cx| snapshot::tree(cx));
    let labels: HashMap<_, _> = update
        .nodes
        .iter()
        .map(|(id, node)| (*id, node.label().unwrap_or_default().to_owned()))
        .collect();
    keys.into_iter()
        .map(|(key, id)| (key, labels.get(&id).cloned().unwrap_or_default()))
        .collect()
}

/// The accessible name of control `id` (a Kit text input records as `<id>.kit`).
pub(super) fn name_of(names: &HashMap<String, String>, id: &str) -> String {
    names
        .get(id)
        .filter(|name| !name.is_empty())
        .or_else(|| names.get(&format!("{id}.kit")))
        .cloned()
        .unwrap_or_default()
}

#[gpui::test]
fn the_section_nav_and_each_sections_controls_are_reachable_without_a_pointer(
    cx: &mut TestAppContext,
) {
    let (view, cx, _) = open(cx, SettingsSection::General);

    // Keyboard: Down then Enter on the nav selects the next section.
    focus(&view, cx, &nav_focus_id(SettingsSection::General));
    key(cx, "down");
    assert_eq!(
        focused(&view, cx),
        Some(nav_focus_id(SettingsSection::Runner))
    );
    key(cx, "enter");
    assert_eq!(section(&view, cx), SettingsSection::Runner);

    // Controller: D-pad down twice and A select Appearance.
    pad(cx, GamepadIntent::Move(Dir::Down));
    pad(cx, GamepadIntent::Move(Dir::Down));
    assert_eq!(
        focused(&view, cx),
        Some(nav_focus_id(SettingsSection::Appearance))
    );
    pad(cx, GamepadIntent::Confirm);
    assert_eq!(section(&view, cx), SettingsSection::Appearance);

    // Tab leaves the nav for the pane and passes every Appearance control.
    let reached = tab_walk(&view, cx, 30);
    assert_in_order(&reached, APPEARANCE);
    assert!(
        reached
            .iter()
            .all(|id| !id.starts_with("settings.general.")),
        "the hidden section has no Tab stops: {reached:?}"
    );

    // Back to General by D-pad up and A, then Tab through its controls.
    focus(&view, cx, &nav_focus_id(SettingsSection::Runner));
    pad(cx, GamepadIntent::Move(Dir::Up));
    pad(cx, GamepadIntent::Confirm);
    assert_eq!(section(&view, cx), SettingsSection::General);
    let reached = tab_walk(&view, cx, 30);
    assert_in_order(&reached, GENERAL);
}

#[gpui::test]
fn the_nav_entries_and_the_walked_controls_have_accessible_names(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx, SettingsSection::General);
    cx.update(|_, cx| cx.set_global(snapshot::Recorder::default()));

    let general = names(cx);
    for entry in SettingsSection::ALL {
        assert_eq!(
            name_of(&general, &nav_focus_id(*entry)),
            entry.title(),
            "{entry:?} nav entry"
        );
    }
    focus(&view, cx, &nav_focus_id(SettingsSection::General));
    for id in tab_walk(&view, cx, 30) {
        assert!(!name_of(&general, &id).is_empty(), "{id} has no name");
    }
    for id in GENERAL {
        assert!(!name_of(&general, id).is_empty(), "{id} has no name");
    }

    page(&view, cx).update(cx, |s, cx| {
        s.restore_section(SettingsSection::Appearance, cx);
    });
    cx.run_until_parked();
    let appearance = names(cx);
    focus(&view, cx, &nav_focus_id(SettingsSection::Appearance));
    for id in tab_walk(&view, cx, 30) {
        assert!(!name_of(&appearance, &id).is_empty(), "{id} has no name");
    }
    for id in APPEARANCE {
        assert!(!name_of(&appearance, id).is_empty(), "{id} has no name");
    }
    assert_eq!(
        name_of(&appearance, "settings.appearance.renderer"),
        "Renderer"
    );
    assert_eq!(
        name_of(&appearance, "settings.appearance.scale"),
        "UI scale"
    );
}
