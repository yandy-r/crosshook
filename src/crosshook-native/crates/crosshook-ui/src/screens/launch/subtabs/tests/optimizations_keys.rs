//! The Optimizations bundled-preset confirmation by keyboard and controller,
//! and the names of the body's controls.
//!
//! With the shell's overlays (production) the confirmation is an overlay
//! dialog: Escape and the controller's B close it without applying. Without
//! overlays (or with the stack full) it is an inline choice, not a modal:
//! Escape leaves it pending, and only its Cancel or Apply answers it.

use crosshook_view_model::launch::options::{LaunchSubTab, OptimizationSection};
use crosshook_view_model::launch::LaunchMethod;
use crosshook_widgets::focus::{FocusId, FocusLayer};
use crosshook_widgets::overlay::{DismissOverlayBack, Overlays};
use gpui::accesskit::Role;
use gpui::{
    div, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _,
    TestAppContext, Window,
};

use super::super::optimizations_tab::OptimizationsTab;
use super::super::{LaunchOptionsHost, LaunchSubTabs};
use super::drawn;
use super::optimizations::{fake_with_catalog, ids};
use super::{host, profile, tabs_with, Fake};
use crate::testing::Simulator;

/// The sub-tabs with the shell's overlay layer, as Hero Detail draws them.
struct OverlayHarness {
    focus: FocusLayer,
    overlays: Overlays,
    tabs: Entity<LaunchSubTabs>,
}

impl Render for OverlayHarness {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let body = LaunchSubTabs::build(&self.tabs, &mut self.focus, window, cx);
        let layers = self.overlays.render(&mut self.focus, window, cx);
        let root = div().size_full().child(body).children(layers);
        let root = self.focus.install(root, |h: &mut Self| &mut h.focus, cx);
        self.overlays.install(root, cx)
    }
}

/// `alpha`'s Optimizations tab over overlays, with a toggle not held by a preset.
fn open_with_overlays(
    fake: &Fake,
    cx: &mut TestAppContext,
) -> (Simulator, Overlays, Entity<OptimizationsTab>) {
    let overlays = cx.update(Overlays::new);
    let host = LaunchOptionsHost {
        overlays: Some(overlays.clone()),
        ..host(fake)
    };
    let tabs = cx.update(|cx| cx.new(|cx| LaunchSubTabs::new(host, cx)));
    let (shared, drawn_tabs) = (overlays.clone(), tabs.clone());
    let (sim, _view) = crate::testing::open(cx, move |window, cx| {
        cx.new(|cx| {
            shared.attach(window, cx, |h: &mut OverlayHarness| &mut h.focus);
            OverlayHarness {
                focus: FocusLayer::new("launch", cx),
                overlays: shared,
                tabs: drawn_tabs,
            }
        })
    })
    .expect("window");
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("alpha", LaunchMethod::ProtonRun, ""), cx);
        t.select(LaunchSubTab::Optimizations, cx);
    });
    cx.run_until_parked();
    let tab = tabs.read_with(cx, |t, _| t.optimizations().clone());
    tab.update(cx, |tab, cx| tab.toggle("cursor", true, cx));
    sim.render(cx);
    (sim, overlays, tab)
}

fn ask(
    sim: &Simulator,
    overlays: &Overlays,
    tab: &Entity<OptimizationsTab>,
    cx: &mut TestAppContext,
) {
    tab.update(cx, |tab, cx| tab.choose_preset("bundled/nvidia_perf", cx));
    sim.render(cx);
    assert_eq!(
        cx.update(|cx| overlays.depth(cx)),
        1,
        "the preset asks first"
    );
    assert!(
        tab.read_with(cx, |tab, _| tab.pending_confirm().is_none()),
        "no inline choice beside the dialog"
    );
}

fn assert_not_applied(
    overlays: &Overlays,
    fake: &Fake,
    tab: &Entity<OptimizationsTab>,
    cx: &mut TestAppContext,
) {
    assert_eq!(cx.update(|cx| overlays.depth(cx)), 0, "the dialog closed");
    assert!(fake.0.borrow().preset_actions.is_empty(), "nothing applied");
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.enabled().to_vec()),
        ids(&["cursor"])
    );
}

#[gpui::test]
fn escape_and_gamepad_b_close_the_preset_dialog_without_applying(cx: &mut TestAppContext) {
    let fake = fake_with_catalog();
    let (sim, overlays, tab) = open_with_overlays(&fake, cx);

    ask(&sim, &overlays, &tab, cx);
    sim.tap_key(cx, "escape");
    assert_not_applied(&overlays, &fake, &tab, cx);

    ask(&sim, &overlays, &tab, cx);
    cx.update_window(sim.window(), |_, window, cx| {
        window.dispatch_action(Box::new(DismissOverlayBack), cx);
    })
    .expect("window");
    sim.render(cx);
    assert_not_applied(&overlays, &fake, &tab, cx);
}

#[gpui::test]
fn escape_leaves_the_inline_choice_pending_and_cancel_answers_it(cx: &mut TestAppContext) {
    let fake = fake_with_catalog();
    let tabs = tabs_with(&fake, cx);
    let (sim, harness) = drawn::open_tabs_at(&tabs, (960., 1600.), cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("alpha", LaunchMethod::ProtonRun, ""), cx);
    });
    cx.run_until_parked();
    let tab = tabs.read_with(cx, |t, _| t.optimizations().clone());
    tab.update(cx, |tab, cx| {
        tab.toggle("cursor", true, cx);
        tab.choose_preset("bundled/nvidia_perf", cx);
    });
    sim.render(cx);
    let cancel = FocusId::from("launch.options.opt.confirm.cancel");
    cx.update_window(sim.window(), |_, window, cx| {
        harness.update(cx, |h, cx| assert!(h.focus.focus(&cancel, window, cx)));
    })
    .expect("window");
    sim.render(cx);

    sim.tap_key(cx, "escape");
    assert!(tab.read_with(cx, |tab, _| tab.pending_confirm().is_some()));
    assert!(sim.drawn(cx, "launch.options.opt.confirm").is_some());
    assert!(fake.0.borrow().preset_actions.is_empty());

    // Enter (the controller's A) on Cancel answers it without applying.
    sim.tap_key(cx, "enter");
    cx.run_until_parked();
    sim.render(cx);
    assert!(tab.read_with(cx, |tab, _| tab.pending_confirm().is_none()));
    assert!(sim.drawn(cx, "launch.options.opt.confirm").is_none());
    assert!(fake.0.borrow().preset_actions.is_empty());
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.enabled().to_vec()),
        ids(&["cursor"])
    );
}

#[gpui::test]
fn the_body_names_its_controls(cx: &mut TestAppContext) {
    let fake = fake_with_catalog();
    let (sim, tabs) = drawn::open(&fake, cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("alpha", LaunchMethod::ProtonRun, ""), cx);
        t.select(LaunchSubTab::Optimizations, cx);
    });
    cx.run_until_parked();
    sim.render(cx);
    let nodes = drawn::nodes(&sim, cx);
    let expected = [
        (Role::ComboBox, "Optimized Presets"),
        (Role::TextInput, "Save current toggles as preset"),
        (Role::Button, "Save preset"),
        (Role::TabList, "Optimization detail level"),
        (Role::Tab, "Recommended"),
        (Role::Tab, "Advanced · 1 option"),
        (Role::CheckBox, "Opt hud"),
        (Role::CheckBox, "Opt nohud"),
        (Role::CheckBox, "Opt cursor"),
        (Role::Button, "More information about Opt hud"),
        (Role::Button, "More information about Opt cursor"),
    ];
    for (role, name) in expected {
        assert!(drawn::has(&nodes, role, name), "{role:?} {name}: {nodes:?}");
    }

    let tab = tabs.read_with(cx, |t, _| t.optimizations().clone());
    tab.update(cx, |tab, cx| {
        tab.select_section(OptimizationSection::Advanced, cx);
    });
    sim.render(cx);
    let nodes = drawn::nodes(&sim, cx);
    assert!(drawn::has(&nodes, Role::CheckBox, "Opt hdr"), "{nodes:?}");
    assert!(drawn::has(
        &nodes,
        Role::Button,
        "More information about Opt hdr"
    ));

    // The inline confirmation's choices are named too.
    tab.update(cx, |tab, cx| {
        tab.toggle("cursor", true, cx);
        tab.choose_preset("bundled/nvidia_perf", cx);
    });
    sim.render(cx);
    let nodes = drawn::nodes(&sim, cx);
    assert!(drawn::has(&nodes, Role::Button, "Cancel"), "{nodes:?}");
    let unnamed: Vec<_> = nodes
        .iter()
        .filter(|(role, name)| {
            matches!(
                role,
                Role::Button | Role::CheckBox | Role::ComboBox | Role::TextInput | Role::Tab
            ) && name.trim().is_empty()
        })
        .collect();
    assert!(unnamed.is_empty(), "unnamed controls: {unnamed:?}");
}
