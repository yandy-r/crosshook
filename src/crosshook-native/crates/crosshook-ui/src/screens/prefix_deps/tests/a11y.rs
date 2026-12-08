//! Keyboard and controller reach over every panel control, and the names a
//! screen reader finds for them.

use crate::gpui_test_node::Node;
use accesskit_consumer::Tree;
use crosshook_view_model::launch::{RepairPrompt, RepairStatus, RestoreState};
use crosshook_widgets::a11y::snapshot;
use gpui::accesskit::Role;
use gpui::{Entity, TestAppContext, VisualTestContext};

use super::{open, Fake, Harness, PACKAGE};

/// The base state's controls: the package row's install, then the actions.
const BASE: [&str; 4] = [
    "prefix-deps.package.0",
    "prefix-deps.check",
    "prefix-deps.install-all",
    "prefix-deps.refresh",
];

pub(super) fn focused(host: &Entity<Harness>, cx: &mut VisualTestContext) -> Option<String> {
    host.read_with(cx, |view, _| {
        view.focus
            .zones()
            .focused()
            .map(|id| id.as_str().to_owned())
    })
}

pub(super) fn focus(host: &Entity<Harness>, cx: &mut VisualTestContext, id: &'static str) {
    host.update_in(cx, |view, window, cx| {
        assert!(view.focus.focus(&id.into(), window, cx), "focus {id}");
    });
    cx.run_until_parked();
}

/// Presses `key` `steps` times from `start`, returning every control that held focus.
fn walk(
    host: &Entity<Harness>,
    cx: &mut VisualTestContext,
    start: &'static str,
    key: &str,
    steps: usize,
) -> Vec<String> {
    focus(host, cx, start);
    let mut reached = vec![start.to_owned()];
    for _ in 0..steps {
        cx.simulate_keystrokes(key);
        cx.run_until_parked();
        reached.extend(focused(host, cx));
    }
    reached
}

fn assert_reached(reached: &[String], expected: &[&str]) {
    for control in expected {
        assert!(
            reached.iter().any(|id| id == control),
            "{control} not reached: {reached:?}"
        );
    }
}

/// Moves the fake into a failed Windows-version restore and lets the panel re-read it.
pub(super) fn needs_repair(host: &Entity<Harness>, fake: &Fake, cx: &mut VisualTestContext) {
    fake.snapshot.borrow_mut().repair = Some(RepairStatus {
        required: true,
        state: Some(RestoreState::Failed),
        in_progress: false,
        last_error: None,
        repair_proton: None,
    });
    let activity = fake.activity.borrow().clone().expect("activity subscribed");
    activity.send(()).unwrap();
    cx.run_until_parked();
    assert_eq!(
        host.read_with(cx, |view, cx| view.panel.read(cx).model.repair_prompt()),
        Some(RepairPrompt::Retry)
    );
}

/// `(role, name)` of every node the last frame recorded.
pub(super) fn spoken(cx: &mut VisualTestContext) -> Vec<(Role, String)> {
    cx.update(|window, cx| {
        snapshot::clear(cx);
        window.refresh();
    });
    cx.run_until_parked();
    let (update, _) = cx.update(|_, cx| snapshot::tree(cx));
    let tree = Tree::new(update, true);
    fn visit(node: Node<'_>, out: &mut Vec<(Role, String)>) {
        out.push((node.role(), node.label().unwrap_or_default()));
        for child in node.children() {
            visit(child, out);
        }
    }
    let mut out = Vec::new();
    visit(tree.state().root(), &mut out);
    out
}

fn has(nodes: &[(Role, String)], role: Role, name: &str) -> bool {
    nodes.iter().any(|(r, n)| *r == role && n == name)
}

#[gpui::test]
fn tab_and_the_d_pad_reach_every_control(cx: &mut TestAppContext) {
    let (host, fake, cx) = open(cx);
    let tabbed = walk(&host, cx, BASE[0], "tab", 8);
    assert_reached(&tabbed, &BASE);
    let backwards = walk(&host, cx, BASE[3], "shift-tab", 8);
    assert_reached(&backwards, &BASE);
    // The controller's D-pad is the arrow keys.
    let mut moved = walk(&host, cx, BASE[0], "down", 4);
    moved.extend(walk(&host, cx, BASE[1], "right", 4));
    assert_reached(&moved, &BASE);

    // The repair prompt's action is a stop too, by Tab and by the D-pad.
    needs_repair(&host, &fake, cx);
    let tabbed = walk(&host, cx, "prefix-deps.refresh", "tab", 8);
    assert_reached(&tabbed, &["prefix-deps.repair"]);
    let moved = walk(&host, cx, "prefix-deps.refresh", "up", 6);
    assert_reached(&moved, &["prefix-deps.repair"]);
}

#[gpui::test]
fn without_a_host_tool_the_install_command_copy_is_reachable(cx: &mut TestAppContext) {
    let (host, fake, cx) = open(cx);
    fake.snapshot.borrow_mut().tool = None;
    let activity = fake.activity.borrow().clone().expect("activity subscribed");
    activity.send(()).unwrap();
    cx.run_until_parked();
    let tabbed = walk(&host, cx, "prefix-deps.refresh", "tab", 8);
    assert_reached(&tabbed, &["prefix-deps.copy", "prefix-deps.refresh"]);
}

#[gpui::test]
fn every_control_has_a_name(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(snapshot::Recorder::default()));
    let (host, fake, cx) = open(cx);
    let nodes = spoken(cx);
    for name in [
        format!("Install {PACKAGE}"),
        "Check Now".to_owned(),
        "Install All Missing (1)".to_owned(),
        "Refresh Status".to_owned(),
    ] {
        assert!(has(&nodes, Role::Button, &name), "{name}: {nodes:?}");
    }
    let unnamed: Vec<_> = nodes
        .iter()
        .filter(|(role, name)| *role == Role::Button && name.trim().is_empty())
        .collect();
    assert!(unnamed.is_empty(), "unnamed controls: {unnamed:?}");

    needs_repair(&host, &fake, cx);
    let nodes = spoken(cx);
    assert!(
        has(&nodes, Role::Button, "Retry Windows Version Restore"),
        "{nodes:?}"
    );

    fake.snapshot.borrow_mut().tool = None;
    let activity = fake.activity.borrow().clone().expect("activity subscribed");
    activity.send(()).unwrap();
    cx.run_until_parked();
    let nodes = spoken(cx);
    assert!(
        has(&nodes, Role::Button, "Copy Protontricks install command"),
        "{nodes:?}"
    );
}
