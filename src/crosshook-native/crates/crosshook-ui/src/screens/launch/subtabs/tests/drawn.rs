//! The drawn sub-tabs: the strip per launch method, the bodies, the chip and
//! the accessibility tree (strip name, badge and button roles).

use crate::gpui_test_node::Node;
use accesskit_consumer::Tree;
use crosshook_view_model::launch::options::{
    launch_autosave_status, LaunchSubTab, OfflineCheck, OfflineSeverity, TRAINER_HASH_MISMATCH,
    UNCACHED_NOTE,
};
use crosshook_view_model::launch::preview::Severity;
use crosshook_view_model::launch::warnings::LaunchWarning;
use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::profile::autosave::AutosaveTone;
use crosshook_widgets::a11y::snapshot;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::form::KeyValueRow;
use gpui::{
    div, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _,
    TestAppContext, Window,
};

use super::super::{LaunchSubTabs, TABS_LABEL};
use super::{edit_rows, profile, record, report, tabs_with, Fake};
use crate::platform::clipboard::Clipboard as _;
use crate::testing::Simulator;

/// Draws the sub-tabs as Hero Detail will: inside a focus layer.
pub(super) struct Harness {
    pub(super) focus: FocusLayer,
    tabs: Entity<LaunchSubTabs>,
}

impl Render for Harness {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let body = LaunchSubTabs::build(&self.tabs, &mut self.focus, window, cx);
        let root = div().size_full().child(body);
        self.focus.install(root, |h: &mut Harness| &mut h.focus, cx)
    }
}

pub(super) fn open(fake: &Fake, cx: &mut TestAppContext) -> (Simulator, Entity<LaunchSubTabs>) {
    let tabs = tabs_with(fake, cx);
    (open_tabs(&tabs, cx), tabs)
}

/// Draws `tabs` (built over any host) in a window.
pub(super) fn open_tabs(tabs: &Entity<LaunchSubTabs>, cx: &mut TestAppContext) -> Simulator {
    open_tabs_at(tabs, (960., 600.), cx).0
}

/// [`open_tabs`] at a `(width, height)` viewport, with the harness whose focus layer a
/// traversal test reads.
pub(super) fn open_tabs_at(
    tabs: &Entity<LaunchSubTabs>,
    viewport: (f32, f32),
    cx: &mut TestAppContext,
) -> (Simulator, Entity<Harness>) {
    cx.update(|cx| cx.set_global(snapshot::Recorder::default()));
    let host = tabs.clone();
    crate::testing::open_at(cx, viewport, move |_, cx| {
        cx.new(|cx| Harness {
            focus: FocusLayer::new("launch", cx),
            tabs: host,
        })
    })
    .expect("window")
}

fn drawn_tabs(sim: &Simulator, cx: &mut TestAppContext) -> usize {
    (0..8)
        .take_while(|index| {
            let selector: &'static str =
                Box::leak(format!("tab:launch.tab.{index}").into_boxed_str());
            sim.drawn(cx, selector).is_some()
        })
        .count()
}

/// `(role, name)` of every node in the last frame's accessibility tree.
pub(super) fn nodes(
    sim: &Simulator,
    cx: &mut TestAppContext,
) -> Vec<(gpui::accesskit::Role, String)> {
    let (update, _) = cx
        .update_window(sim.window(), |_, _, cx| snapshot::tree(cx))
        .expect("window");
    let tree = Tree::new(update, true);
    fn walk(node: Node<'_>, out: &mut Vec<(gpui::accesskit::Role, String)>) {
        out.push((node.role(), node.label().unwrap_or_default()));
        for child in node.children() {
            walk(child, out);
        }
    }
    let mut out = Vec::new();
    walk(tree.state().root(), &mut out);
    out
}

pub(super) fn has(
    nodes: &[(gpui::accesskit::Role, String)],
    role: gpui::accesskit::Role,
    name: &str,
) -> bool {
    nodes.iter().any(|(r, n)| *r == role && n == name)
}

#[gpui::test]
fn the_strip_draws_each_methods_tabs(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let (sim, tabs) = open(&fake, cx);
    for (method, count) in [
        (LaunchMethod::Native, 2),
        (LaunchMethod::ProtonRun, 6),
        (LaunchMethod::SteamApplaunch, 7),
    ] {
        tabs.update(cx, |t, cx| t.sync_profile(profile("alpha", method, ""), cx));
        cx.run_until_parked();
        sim.render(cx);
        assert_eq!(drawn_tabs(&sim, cx), count, "{method:?}");
    }
    let nodes = nodes(&sim, cx);
    assert!(
        has(&nodes, gpui::accesskit::Role::TabList, TABS_LABEL),
        "{nodes:?}"
    );
    assert!(has(&nodes, gpui::accesskit::Role::Tab, "Steam Options"));
}

#[gpui::test]
fn the_bodies_follow_the_selection(cx: &mut TestAppContext) {
    let fake = Fake::default();
    fake.0
        .borrow_mut()
        .records
        .insert("alpha".into(), record(&[("DXVK_HUD", "1")]));
    fake.0.borrow_mut().report = Some(report(100, &[]));
    let (sim, tabs) = open(&fake, cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(
            profile("alpha", LaunchMethod::ProtonRun, "/games/trainer.exe"),
            cx,
        );
    });
    cx.run_until_parked();
    sim.render(cx);
    // A ready report causes no switch: the first tab (Optimizations) shows.
    assert!(sim.drawn(cx, "section:Launch Optimizations").is_some());

    tabs.update(cx, |t, cx| t.select(LaunchSubTab::Environment, cx));
    sim.render(cx);
    assert!(sim
        .drawn(cx, "section:Custom Environment Variables")
        .is_some());
    assert!(sim
        .drawn(
            cx,
            "Custom variables override built-in launch optimization variables when keys conflict."
        )
        .is_some());
    let nodes = nodes(&sim, cx);
    assert!(
        has(&nodes, gpui::accesskit::Role::TextInput, "Key"),
        "{nodes:?}"
    );
    assert!(has(
        &nodes,
        gpui::accesskit::Role::Button,
        "Remove this environment variable row"
    ));
    assert!(has(&nodes, gpui::accesskit::Role::Button, "Add variable"));
}

#[gpui::test]
fn the_offline_body_draws_the_badge_checks_and_warning_actions(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let mut ready = report(72, &[]);
    ready.checks = vec![OfflineCheck {
        field: "trainer.path".into(),
        path: Some("/games/trainer.exe".into()),
        message: "Trainer file found".into(),
        severity: OfflineSeverity::Info,
        remediation: None,
    }];
    fake.0.borrow_mut().report = Some(ready);
    let (sim, tabs) = open(&fake, cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(
            profile("alpha", LaunchMethod::ProtonRun, "/games/trainer.exe"),
            cx,
        );
        t.select(LaunchSubTab::Offline, cx);
        t.on_launch_warnings(
            &[LaunchWarning {
                message: "The trainer changed since its hash was stored.".into(),
                help: "Update the stored hash if you replaced the trainer.".into(),
                severity: Severity::Warning,
                code: Some(TRAINER_HASH_MISMATCH.into()),
            }],
            cx,
        );
    });
    cx.run_until_parked();
    sim.render(cx);
    let badge = sim.find(cx, "launch.options.offline.badge");
    assert_eq!(badge.role(), Some(gpui::Role::Status));
    assert!(sim.drawn(cx, "trainer.path: Trainer file found").is_some());
    assert!(sim.drawn(cx, "Checked 2026-12-02T12:00:00Z").is_some());
    assert!(
        sim.drawn(cx, UNCACHED_NOTE).is_none(),
        "cached reports carry no note"
    );
    let nodes = nodes(&sim, cx);
    assert!(
        has(&nodes, gpui::accesskit::Role::Button, "Update stored hash"),
        "{nodes:?}"
    );
    let list = sim.find(cx, "launch.options.offline.warnings");
    assert_eq!(list.role(), Some(gpui::Role::List));
    assert_eq!(list.label(), Some("Launch path warnings"));
}

#[gpui::test]
fn the_chip_reports_saved_and_failed_writes(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let (sim, tabs) = open(&fake, cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("alpha", LaunchMethod::Native, ""), cx);
    });
    cx.run_until_parked();
    let chip = |cx: &mut TestAppContext| {
        tabs.read_with(cx, |t, cx| {
            launch_autosave_status(t.environment().read(cx).autosave_status(), None)
        })
    };
    edit_rows(&tabs, vec![KeyValueRow::new("", "")], None, cx);
    edit_rows(&tabs, vec![KeyValueRow::new("A", "1")], Some(0), cx);
    tabs.update(cx, LaunchSubTabs::flush);
    cx.run_until_parked();
    sim.render(cx);
    let saved = chip(cx);
    assert_eq!(
        (saved.tone, saved.label),
        (AutosaveTone::Success, "Saved automatically")
    );
    assert!(sim.drawn(cx, "launch.options.autosave").is_some());

    fake.0.borrow_mut().fail = true;
    edit_rows(&tabs, vec![KeyValueRow::new("A", "2")], Some(0), cx);
    tabs.update(cx, LaunchSubTabs::flush);
    cx.run_until_parked();
    sim.render(cx);
    let failed = chip(cx);
    assert_eq!(failed.tone, AutosaveTone::Error);
    let nodes = nodes(&sim, cx);
    assert!(
        has(&nodes, gpui::accesskit::Role::Button, "Retry"),
        "{nodes:?}"
    );
}

#[gpui::test]
fn the_argument_and_steam_bodies_draw_their_controls(cx: &mut TestAppContext) {
    let fake = super::command_args::fake_with_catalog();
    let (sim, tabs) = open(&fake, cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("alpha", LaunchMethod::SteamApplaunch, ""), cx);
        t.select(LaunchSubTab::CommandArguments, cx);
    });
    cx.run_until_parked();
    let args_tab = tabs.read_with(cx, |t, _| t.command_args().clone());
    args_tab.update(cx, |tab, cx| tab.toggle("dx12", true, cx));
    sim.render(cx);
    assert!(sim.drawn(cx, "section:Launch Command Arguments").is_some());
    let args_nodes = nodes(&sim, cx);
    assert!(
        has(&args_nodes, gpui::accesskit::Role::CheckBox, "Arg dx12"),
        "{args_nodes:?}"
    );
    assert!(has(
        &args_nodes,
        gpui::accesskit::Role::Button,
        "More information about Arg dx11"
    ));
    assert!(has(&args_nodes, gpui::accesskit::Role::Button, "Add token"));
    // Advanced entries sit behind the detail-level tabs.
    assert!(!has(&args_nodes, gpui::accesskit::Role::CheckBox, "Arg vk"));

    tabs.update(cx, |t, cx| t.select(LaunchSubTab::SteamOptions, cx));
    cx.executor()
        .advance_clock(super::super::steam_options_tab::PREVIEW_DEBOUNCE);
    cx.run_until_parked();
    sim.render(cx);
    assert!(sim.drawn(cx, "steam:%command% -dx12").is_some());
    for step in [
        "1. Open Steam and find the game in your Library.",
        "2. Open the game’s Properties.",
        "3. Select General.",
        "4. Paste the line into Launch Options.",
    ] {
        assert!(sim.drawn(cx, step).is_some(), "missing {step}");
    }
    let preview = sim.find(cx, "launch.options.steam.preview");
    assert_eq!(preview.role(), Some(gpui::Role::Code));
    let steam_nodes = nodes(&sim, cx);
    assert!(
        has(&steam_nodes, gpui::accesskit::Role::Button, "Copy"),
        "{steam_nodes:?}"
    );
    sim.click(cx, "launch.options.steam.copy");
    let clipboard = fake.0.borrow().clipboard.clone();
    assert_eq!(
        cx.update(|cx| clipboard.read_text(cx)).as_deref(),
        Some("%command% -dx12")
    );

    // A new draft that the builder rejects must clear the previous Copy action.
    let error = "Invalid environment variable name";
    fake.0.borrow_mut().steam_preview_error = Some(error.into());
    args_tab.update(cx, |tab, cx| tab.toggle("dx12", false, cx));
    cx.run_until_parked();
    cx.executor()
        .advance_clock(super::super::steam_options_tab::PREVIEW_DEBOUNCE);
    cx.run_until_parked();
    sim.render(cx);

    assert!(sim
        .drawn(cx, "banner:Invalid environment variable name")
        .is_some());
    let alert = sim.find(cx, "launch.options.steam.error");
    assert_eq!(alert.role(), Some(gpui::Role::Alert));
    assert!(sim.try_find(cx, "launch.options.steam.copy").is_none());
}

#[gpui::test]
fn the_steam_app_launch_warning_follows_the_active_runner_and_app_id(cx: &mut TestAppContext) {
    let (sim, tabs) = open(&Fake::default(), cx);
    for (method, app_id, expected) in [
        (LaunchMethod::ProtonRun, "12345", true),
        (LaunchMethod::ProtonRun, " ", false),
        (LaunchMethod::SteamApplaunch, "12345", false),
    ] {
        let mut active = profile("alpha", method, "").unwrap();
        active.has_steam_app_id = !app_id.trim().is_empty();
        tabs.update(cx, |t, cx| t.sync_profile(Some(active), cx));
        cx.run_until_parked();
        sim.render(cx);
        assert_eq!(
            sim.drawn(cx, "banner:This profile has a Steam App ID. Use Steam App Launch (steam_applaunch) so Steam starts the game.")
                .is_some(),
            expected
        );
    }
}

#[gpui::test]
fn the_protondb_card_draws_its_guidance_and_suggestions(cx: &mut TestAppContext) {
    use crosshook_view_model::launch::options::protondb::{
        EnvSuggestion, EnvVarSuggestion, LookupResult, LookupState, RecommendationGroup, Snapshot,
        SuggestionSet, SuggestionStatus,
    };
    let fake = Fake::default();
    fake.0.borrow_mut().lookup = Some(LookupResult {
        state: LookupState::Stale,
        cache: None,
        snapshot: Some(Snapshot {
            tier: "gold".into(),
            total_reports: Some(12),
            groups: vec![RecommendationGroup {
                group_id: "g".into(),
                title: "Fixes".into(),
                env_vars: vec![EnvSuggestion {
                    key: "DXVK_ASYNC".into(),
                    value: "1".into(),
                    source_label: "Reports".into(),
                    supporting_report_count: Some(2),
                }],
                ..RecommendationGroup::default()
            }],
            ..Snapshot::default()
        }),
    });
    fake.0.borrow_mut().suggestions = SuggestionSet {
        env_vars: vec![EnvVarSuggestion {
            key: "WINEDEBUG".into(),
            value: "-all".into(),
            status: SuggestionStatus::Conflict,
            supporting_report_count: 1,
        }],
        ..SuggestionSet::default()
    };
    let (sim, tabs) = open(&fake, cx);
    tabs.update(cx, |t, cx| {
        let mut shown = profile("alpha", LaunchMethod::ProtonRun, "").expect("profile");
        shown.steam_app_id = "620".into();
        t.sync_profile(Some(shown), cx);
        t.select(LaunchSubTab::Environment, cx);
    });
    cx.run_until_parked();
    sim.render(cx);
    let card = sim.find(cx, "launch.options.protondb");
    assert_eq!(card.role(), Some(gpui::Role::Region));
    assert_eq!(card.label(), Some("ProtonDB Guidance"));
    assert!(sim.drawn(cx, "pill:Gold").is_some());
    assert!(
        sim.drawn(cx, "pill:Stale").is_some(),
        "a stale lookup carries a stale badge next to the tier"
    );
    assert!(sim.drawn(cx, "Reports: 12").is_some());
    assert!(sim
        .drawn(
            cx,
            "banner:Showing cached ProtonDB guidance because the live lookup failed."
        )
        .is_some());
    assert!(sim.drawn(cx, "code:DXVK_ASYNC=1").is_some());
    assert!(sim.drawn(cx, "Reports • 2 supporting reports").is_some());
    assert!(sim.drawn(cx, "pill:⚠ Conflict").is_some());
    let nodes = nodes(&sim, cx);
    for name in [
        "Apply Suggested Env Vars",
        "Refresh",
        "Copy",
        "Overwrite",
        "Dismiss",
    ] {
        assert!(
            has(&nodes, gpui::accesskit::Role::Button, name),
            "{name}: {nodes:?}"
        );
    }
}

#[gpui::test]
fn an_uncached_offline_report_says_no_hash_baseline_was_stored(cx: &mut TestAppContext) {
    let fake = Fake::default();
    let mut uncached = report(90, &[]);
    uncached.uncached = true;
    fake.0.borrow_mut().report = Some(uncached);
    let (sim, tabs) = open(&fake, cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(
            profile("alpha", LaunchMethod::ProtonRun, "/games/trainer.exe"),
            cx,
        );
        t.select(LaunchSubTab::Offline, cx);
    });
    cx.run_until_parked();
    sim.render(cx);
    assert!(sim.drawn(cx, UNCACHED_NOTE).is_some());
}
