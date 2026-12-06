//! The Launch options tab inside the real shell (M3-08): the mounted sub-tabs
//! autosave and the Overview's launch summary follows, tab and sub-tab picks
//! are history locations, a profile switch neither loses nor cross-writes a
//! pending edit, and the controller path in and out of the tab.

use crosshook_view_model::hero::HeroIntent;
use crosshook_view_model::launch::options::{LaunchSubTab, OptimizationEntry};
use crosshook_widgets::focus::Zone;
use crosshook_widgets::form::KeyValueRow;

use super::*;
use crate::screens::launch::subtabs::tests::{self as subtab_tests, edit_rows};
use crate::screens::launch::subtabs::LaunchSubTabs;

fn optimization(id: &str) -> OptimizationEntry {
    OptimizationEntry {
        id: id.into(),
        label: format!("Opt {id}"),
        category: "performance".into(),
        applicable_methods: vec!["proton_run".into()],
        ..OptimizationEntry::default()
    }
}

pub(super) fn fake_options() -> subtab_tests::Fake {
    let fake = subtab_tests::Fake::default();
    fake.0.borrow_mut().optimization_catalog = Some(vec![optimization("hud"), optimization("hdr")]);
    fake
}

/// The hero shell with the launch options sub-tabs over `fake`.
pub(super) fn open_with_options(
    cx: &mut TestAppContext,
) -> (Entity<Shell>, &mut VisualTestContext, subtab_tests::Fake) {
    let fake = fake_options();
    let (mut host, _harness) = shell_host();
    if let Some(hero) = host.hero.as_mut() {
        hero.launch_options = Some(subtab_tests::host(&fake));
    }
    let (view, cx) = open_with_host(cx, host);
    (view, cx, fake)
}

pub(super) fn options(view: &Entity<Shell>, cx: &mut VisualTestContext) -> Entity<LaunchSubTabs> {
    hero(view, cx).read_with(cx, |s, _| s.launch_options().cloned().expect("mounted"))
}

fn sub_tab(view: &Entity<Shell>, cx: &mut VisualTestContext) -> Option<LaunchSubTab> {
    options(view, cx).read_with(cx, |o, _| o.selected())
}

fn shown_profile(view: &Entity<Shell>, cx: &mut VisualTestContext) -> Option<String> {
    options(view, cx).read_with(cx, |o, _| o.profile().map(|p| p.name.clone()))
}

/// Focuses the Hero strip and walks right to Launch options.
pub(super) fn walk_to_launch_options(view: &Entity<Shell>, cx: &mut VisualTestContext) {
    focus(view, cx, tab_focus_id(0));
    cx.simulate_keystrokes("right right");
    settle(cx);
    assert_eq!(tab(view, cx), Some(HeroTab::LaunchOptions));
}

/// Walks the sub-tab strip right until `target` is selected.
fn walk_sub_tabs_to(view: &Entity<Shell>, cx: &mut VisualTestContext, target: LaunchSubTab) {
    focus(view, cx, "launch.tab.0");
    let tabs = options(view, cx).read_with(cx, |o, _| o.tabs());
    let index = tabs.iter().position(|&t| t == target).expect("visible");
    for _ in 0..index {
        cx.simulate_keystrokes("right");
        settle(cx);
    }
    assert_eq!(sub_tab(view, cx), Some(target));
}

#[gpui::test]
fn the_tab_draws_the_sub_tabs_and_an_optimization_toggle_updates_the_overview(
    cx: &mut TestAppContext,
) {
    let (view, cx, fake) = open_with_options(cx);
    enter_alpha(&view, cx);
    assert!(cx
        .debug_bounds("hero.overview.optimizations:None enabled")
        .is_some());
    walk_to_launch_options(&view, cx);
    assert!(
        cx.debug_bounds("launch.options").is_some(),
        "sub-tabs drawn"
    );
    assert!(cx.debug_bounds("hero.placeholder").is_none());
    assert_eq!(shown_profile(&view, cx).as_deref(), Some("alpha"));
    walk_sub_tabs_to(&view, cx, LaunchSubTab::Optimizations);

    let optimizations = options(&view, cx).read_with(cx, |o, _| o.optimizations().clone());
    optimizations.update(cx, |tab, cx| tab.toggle("hud", true, cx));
    // The write goes out after the autosave debounce.
    cx.executor().advance_clock(Duration::from_secs(3));
    settle(cx);
    let saves = fake.0.borrow().optimization_saves.clone();
    assert_eq!(saves.len(), 1, "autosaved once");
    assert_eq!(saves[0].0, "alpha");
    assert_eq!(saves[0].1.enabled_option_ids, ["hud"]);

    cx.simulate_keystrokes("ctrl-pageup ctrl-pageup");
    settle(cx);
    assert_eq!(tab(&view, cx), Some(HeroTab::Overview));
    assert!(
        cx.debug_bounds("hero.overview.optimizations:1 enabled")
            .is_some(),
        "the launch summary shows the toggle"
    );
}

#[gpui::test]
fn hero_tab_and_sub_tab_switches_are_history_entries(cx: &mut TestAppContext) {
    let (view, cx, _fake) = open_with_options(cx);
    enter_alpha(&view, cx);
    let start = view.read_with(cx, |s, _| s.route_state().clone());
    walk_to_launch_options(&view, cx);
    let first = sub_tab(&view, cx).expect("a sub-tab");
    walk_sub_tabs_to(&view, cx, LaunchSubTab::MangoHud);
    let location = view.read_with(cx, |s, _| s.route_state().hero.clone());
    assert_eq!(
        location.map(|l| (l.tab, l.launch_tab)),
        Some((HeroTab::LaunchOptions, Some(LaunchSubTab::MangoHud)))
    );

    // Back walks the sub-tabs, then the Hero tabs.
    let mut seen = Vec::new();
    while view.read_with(cx, |s, _| s.route_state().hero.is_some())
        && view.read_with(cx, |s, _| s.route_state() != &start)
    {
        cx.simulate_keystrokes("alt-left");
        settle(cx);
        let location = view.read_with(cx, |s, _| s.route_state().hero.clone());
        let location = location.expect("a Hero location");
        assert_eq!(
            Some(location.tab),
            tab(&view, cx),
            "history and the shown tab agree"
        );
        if location.launch_tab.is_some() {
            assert_eq!(
                location.launch_tab,
                sub_tab(&view, cx),
                "the sub-tab is restored"
            );
        }
        seen.push((location.tab, location.launch_tab));
    }
    assert_eq!(seen.last(), Some(&(HeroTab::Overview, None)));
    assert!(seen.contains(&(HeroTab::LaunchOptions, Some(first))));
    assert!(seen.contains(&(HeroTab::Profiles, None)));

    // Forward restores the visited sub-tab.
    for _ in 0..seen.len() {
        cx.simulate_keystrokes("alt-right");
        settle(cx);
    }
    assert_eq!(tab(&view, cx), Some(HeroTab::LaunchOptions));
    assert_eq!(sub_tab(&view, cx), Some(LaunchSubTab::MangoHud));
}

#[gpui::test]
fn a_profile_switch_writes_pending_edits_to_the_outgoing_profile_only(cx: &mut TestAppContext) {
    let (view, cx, fake) = open_with_options(cx);
    enter_alpha(&view, cx);
    walk_to_launch_options(&view, cx);
    let options = options(&view, cx);
    // An optimization write in flight and an Environment edit not yet blurred.
    fake.0.borrow_mut().hold = true;
    let tab = options.read_with(cx, |o, _| o.optimizations().clone());
    tab.update(cx, |tab, cx| tab.toggle("hdr", true, cx));
    edit_rows(&options, vec![KeyValueRow::new("", "")], None, cx);
    edit_rows(&options, vec![KeyValueRow::new("A", "1")], None, cx);

    hero(&view, cx).update(cx, |s, cx| {
        s.send(HeroIntent::SelectProfile("alpha-coop".into()), cx);
    });
    settle(cx);
    // Release every held write, including any queued behind the first.
    for _ in 0..4 {
        let held: Vec<_> = fake.0.borrow_mut().held.drain(..).collect();
        for release in held {
            let _ = release.send(());
        }
        settle(cx);
    }
    let backend = fake.0.borrow();
    assert!(
        backend
            .optimization_saves
            .iter()
            .all(|(name, _)| name == "alpha"),
        "nothing written to the incoming profile: {:?}",
        backend.optimization_saves
    );
    assert_eq!(
        backend
            .optimization_saves
            .last()
            .map(|(_, r)| r.enabled_option_ids.clone()),
        Some(vec!["hdr".to_owned()])
    );
    assert!(backend.saves.iter().all(|(name, _)| name == "alpha"));
    assert_eq!(
        backend.saves.last().map(|(_, r)| r.clone()),
        Some(subtab_tests::record(&[("A", "1")])),
        "the unblurred edit was flushed to the outgoing profile"
    );
    drop(backend);
    assert_eq!(shown_profile(&view, cx).as_deref(), Some("alpha-coop"));
    let incoming = tab.read_with(cx, |t, _| t.enabled().to_vec());
    assert!(
        incoming.is_empty(),
        "the incoming profile shows its own record"
    );
    assert!(!options.read_with(cx, LaunchSubTabs::has_unsaved));
}

#[gpui::test]
fn the_controller_path_enters_the_tab_and_backs_out_to_the_grid(cx: &mut TestAppContext) {
    let (view, cx, _fake) = open_with_options(cx);
    // A on the grid opens Hero with focus on its strip.
    enter_alpha(&view, cx);
    assert_eq!(focused(&view, cx), Some(tab_focus_id(0).to_string()));
    // D-pad right along the strip keeps focus there.
    cx.simulate_keystrokes("right right");
    settle(cx);
    assert_eq!(tab(&view, cx), Some(HeroTab::LaunchOptions));
    assert_eq!(focused(&view, cx), Some(tab_focus_id(2).to_string()));
    // A on the shown tab enters it: focus lands on the sub-tab strip.
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert_eq!(focused(&view, cx).as_deref(), Some("launch.tab.0"));
    cx.simulate_keystrokes("right");
    settle(cx);
    assert_eq!(focused(&view, cx).as_deref(), Some("launch.tab.1"));
    // LB/RB (Shift+F6/F6) still cycle the app zones.
    cx.simulate_keystrokes("f6");
    settle(cx);
    assert_ne!(
        view.read_with(cx, |s, _| s.focus().zones().zone()),
        Zone::Content
    );
    focus(&view, cx, "launch.tab.1");
    // B returns to the Hero strip, then leaves Hero for the grid.
    cx.dispatch_action(DismissOverlayBack);
    settle(cx);
    assert_eq!(focused(&view, cx), Some(tab_focus_id(2).to_string()));
    assert_eq!(tab(&view, cx), Some(HeroTab::LaunchOptions));
    cx.dispatch_action(DismissOverlayBack);
    settle(cx);
    assert!(!hero(&view, cx).read_with(cx, |s, _| s.view_model().is_open()));
    assert_eq!(focused(&view, cx).as_deref(), Some("library.grid"));
}

#[gpui::test]
fn entering_from_the_overview_focuses_the_sub_tabs_and_escape_returns_to_the_strip(
    cx: &mut TestAppContext,
) {
    let (view, cx, _fake) = open_with_options(cx);
    enter_alpha(&view, cx);
    focus(&view, cx, super::super::overview::LAUNCH_CONFIG_ID);
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert_eq!(tab(&view, cx), Some(HeroTab::LaunchOptions));
    assert_eq!(focused(&view, cx).as_deref(), Some("launch.tab.0"));
    cx.simulate_keystrokes("escape");
    settle(cx);
    assert_eq!(focused(&view, cx), Some(tab_focus_id(2).to_string()));
    assert_eq!(tab(&view, cx), Some(HeroTab::LaunchOptions));
}

#[gpui::test]
fn a_sub_tab_pick_after_the_launch_button_is_still_a_history_entry(cx: &mut TestAppContext) {
    let (view, cx, _fake) = open_with_options(cx);
    enter_alpha(&view, cx);
    // Launch shows the Launch options tab without a history entry.
    hero(&view, cx).update(cx, |s, cx| s.send(HeroIntent::Launch, cx));
    settle(cx);
    assert_eq!(tab(&view, cx), Some(HeroTab::LaunchOptions));
    walk_sub_tabs_to(&view, cx, LaunchSubTab::MangoHud);
    let location = view.read_with(cx, |s, _| s.route_state().hero.clone());
    assert_eq!(
        location.map(|l| (l.tab, l.launch_tab)),
        Some((HeroTab::LaunchOptions, Some(LaunchSubTab::MangoHud)))
    );
    // A Hero tab pick still routes from the shown tab.
    cx.simulate_keystrokes("ctrl-pageup");
    settle(cx);
    assert_eq!(tab(&view, cx), Some(HeroTab::Profiles));
}

#[gpui::test]
fn a_rename_in_the_profiles_editor_moves_the_sub_tabs_to_the_new_name(cx: &mut TestAppContext) {
    let (view, cx, fake) = open_with_options(cx);
    enter_alpha(&view, cx);
    walk_to_launch_options(&view, cx);
    // The game's second profile, so the renamed one leaves the game in the Library.
    hero(&view, cx).update(cx, |s, cx| {
        s.send(HeroIntent::SelectProfile("alpha-coop".into()), cx);
    });
    settle(cx);
    assert_eq!(shown_profile(&view, cx).as_deref(), Some("alpha-coop"));
    // An Environment edit typed but not yet blurred when the rename lands.
    let options = options(&view, cx);
    edit_rows(&options, vec![KeyValueRow::new("", "")], None, cx);
    edit_rows(&options, vec![KeyValueRow::new("A", "1")], None, cx);
    hero(&view, cx).update(cx, |s, cx| {
        s.send(
            HeroIntent::ProfileRenamed {
                from: "alpha-coop".into(),
                to: "alpha-duo".into(),
            },
            cx,
        );
    });
    settle(cx);
    assert_eq!(tab(&view, cx), Some(HeroTab::LaunchOptions));
    assert_eq!(shown_profile(&view, cx).as_deref(), Some("alpha-duo"));
    options.update(cx, LaunchSubTabs::flush);
    settle(cx);
    let saves = fake.0.borrow().saves.clone();
    assert!(
        saves.iter().all(|(name, _)| name != "alpha-coop"),
        "nothing is written under the old name: {saves:?}"
    );
}

#[gpui::test]
fn closing_the_window_writes_pending_launch_option_edits_first(cx: &mut TestAppContext) {
    let (view, cx, fake) = open_with_options(cx);
    enter_alpha(&view, cx);
    walk_to_launch_options(&view, cx);
    let options = options(&view, cx);
    // Typed but not blurred: only a flush writes it.
    edit_rows(&options, vec![KeyValueRow::new("", "")], None, cx);
    edit_rows(&options, vec![KeyValueRow::new("A", "1")], None, cx);
    assert!(!cx.simulate_close(), "the close waits for the write");
    cx.run_until_parked();
    assert_eq!(
        fake.0.borrow().saves.last().cloned(),
        Some(("alpha".to_owned(), subtab_tests::record(&[("A", "1")]))),
        "the edit was written before the window closed"
    );
}

#[test]
fn the_overview_command_line_follows_the_launch_summary() {
    use crate::screens::launch::flow::{CommandSummary, PREVIEW_FAILED};

    use crate::screens::hero::overview::command_text;

    assert_eq!(command_text(None), "Not available");
    assert_eq!(
        command_text(Some(&CommandSummary::Unavailable)),
        "Not available"
    );
    assert_eq!(
        command_text(Some(&CommandSummary::Loading)),
        "Building preview…"
    );
    assert_eq!(
        command_text(Some(&CommandSummary::Failed(PREVIEW_FAILED))),
        PREVIEW_FAILED
    );
    assert_eq!(
        command_text(Some(&CommandSummary::Ready("proton run game.exe".into()))),
        "proton run game.exe"
    );
    // Control characters never reach the line, and it stays one line.
    let shown = command_text(Some(&CommandSummary::Ready("a\nb\u{1b}[31m".into())));
    assert!(!shown.contains(['\n', '\u{1b}']), "{shown:?}");
}

/// YAN-3032 desktop check: the sub-tab panels run below the fold at 1280x800,
/// so tabbing into a panel must scroll the Hero page to the focused control
/// (the page scroller owns `launch.` ids).
#[gpui::test]
fn keyboard_moves_into_the_sub_tabs_reveal_them_below_the_fold(cx: &mut TestAppContext) {
    let (view, cx, _fake) = open_with_options(cx);
    cx.update(|_, cx| {
        let options = crosshook_widgets::theme::ThemeOptions {
            reduced_motion: true,
            ..crosshook_widgets::theme::ThemeOptions::default()
        };
        Theme::set_global(Theme::new(options), cx);
    });
    cx.simulate_resize(size(px(1280.), px(800.)));
    enter_alpha(&view, cx);
    walk_to_launch_options(&view, cx);
    let scroll = hero(&view, cx).read_with(cx, |s, _| s.scroll_handle().clone());
    assert_eq!(f32::from(scroll.offset().y), 0.0);
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert_eq!(focused(&view, cx).as_deref(), Some("launch.tab.0"));
    let after_enter = f32::from(scroll.offset().y);
    cx.simulate_keystrokes("tab tab tab tab tab tab");
    settle(cx);
    let focused_id = focused(&view, cx).unwrap_or_default();
    assert!(
        focused_id.starts_with("launch."),
        "focus stayed in the panel: {focused_id}"
    );
    assert!(
        f32::from(scroll.offset().y) < after_enter,
        "tabbing into the panel scrolled the page ({} vs {after_enter})",
        f32::from(scroll.offset().y)
    );
}
