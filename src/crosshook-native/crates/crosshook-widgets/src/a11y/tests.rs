//! The gallery's accessibility tree, read through `accesskit_consumer`, and the announcer's
//! behaviour in a real gpui window.

use std::time::Duration;

use accesskit_consumer::{common_filter, Tree};
use gpui::{
    accesskit, px, size, AppContext as _, Bounds, Entity, TestAppContext, VisualTestContext,
    WindowBounds, WindowOptions,
};

use super::gallery::{
    A11yGallery, ASSERTIVE_MESSAGE, CARDS, DIALOG_LABEL, POLITE_MESSAGE, ROUTES, TOAST_TITLE,
};
use super::live::Outcome;
use super::snapshot::{self, Recorder};
use crate::overlay::{Politeness, ToastSpec};

fn open(cx: &mut TestAppContext) -> (Entity<A11yGallery>, &mut VisualTestContext) {
    cx.update(|cx| cx.set_global(Recorder::default()));
    let window = cx.update(|cx| {
        let bounds = Bounds {
            origin: gpui::Point::default(),
            size: size(px(1400.), px(800.)),
        };
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |window, cx| cx.new(|cx| A11yGallery::new(window, cx)),
        )
        .expect("open window")
    });
    let gallery = window.root(cx).expect("gallery view");
    let cx = VisualTestContext::from_window(window.into(), cx).into_mut();
    cx.run_until_parked();
    // The first frame registers the focusables; the second draws with them.
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    (gallery, cx)
}

/// What a screen reader learns about one node.
#[derive(Debug, Clone, PartialEq)]
struct Seen {
    key: String,
    role: accesskit::Role,
    name: Option<String>,
    toggled: Option<accesskit::Toggled>,
    disabled: bool,
    clickable: bool,
    focusable: bool,
    children: Vec<(accesskit::Role, Option<String>)>,
    live: accesskit::Live,
    modal: bool,
}

/// A node's accessible name as the AT-SPI adapter computes it: a label's name is its value.
fn name(node: &crate::gpui_test_node::Node<'_>) -> Option<String> {
    if node.label_comes_from_value() {
        node.value()
    } else {
        node.label()
    }
}

/// The recorded tree as a screen reader sees it, through `accesskit_consumer`.
fn seen(cx: &mut VisualTestContext) -> Vec<Seen> {
    let (update, keys) = cx.update(|_, cx| snapshot::tree(cx));
    let tree = Tree::new(update, true);
    let state = tree.state();
    let root = state.root();
    assert_eq!(root.children().len(), keys.len());
    keys.into_iter()
        .zip(root.children())
        .map(|((key, _), node)| Seen {
            key,
            role: node.role(),
            name: node.label(),
            toggled: node.toggled(),
            disabled: node.is_disabled(),
            clickable: node.supports_action(accesskit::Action::Click, &common_filter),
            focusable: node.supports_action(accesskit::Action::Focus, &common_filter),
            children: node
                .children()
                .map(|child| (child.role(), name(&child)))
                .collect(),
            live: node.live(),
            modal: node.is_modal(),
        })
        .collect()
}

fn find<'a>(seen: &'a [Seen], key: &str) -> &'a Seen {
    seen.iter()
        .find(|s| s.key == key)
        .unwrap_or_else(|| panic!("no node {key} in {seen:#?}"))
}

#[gpui::test]
fn every_gallery_control_has_a_name_and_a_role(cx: &mut TestAppContext) {
    let (_, cx) = open(cx);
    let seen = seen(cx);

    let expected = [
        ("nav.library", accesskit::Role::Tab, ROUTES[0]),
        ("nav.profiles", accesskit::Role::Tab, ROUTES[1]),
        ("nav.settings", accesskit::Role::Tab, ROUTES[2]),
        ("save", accesskit::Role::Button, "Save"),
        ("launch", accesskit::Role::Button, "Launch"),
        ("mangohud", accesskit::Role::CheckBox, "Use MangoHud"),
        ("gamescope", accesskit::Role::Switch, "Gamescope"),
        ("proton", accesskit::Role::ComboBox, "Proton version"),
        ("volume", accesskit::Role::Slider, "Volume"),
        ("card.0", accesskit::Role::ListItem, CARDS[0]),
        (
            "announce.polite",
            accesskit::Role::Button,
            "Announce polite",
        ),
        (
            "announce.assertive",
            accesskit::Role::Button,
            "Announce assertive",
        ),
    ];
    for (key, role, name) in expected {
        let node = find(&seen, key);
        assert_eq!(node.role, role, "{key}");
        assert_eq!(node.name.as_deref(), Some(name), "{key}");
    }
    // Every focusable is named: nothing reaches the screen reader as a bare role.
    for node in seen.iter().filter(|s| !s.key.starts_with("live.")) {
        assert!(
            node.name.as_deref().is_some_and(|n| !n.is_empty()),
            "{node:?}"
        );
    }
}

#[gpui::test]
fn checkboxes_and_switches_report_their_state(cx: &mut TestAppContext) {
    let (gallery, cx) = open(cx);
    let seen = seen(cx);
    assert_eq!(
        find(&seen, "mangohud").toggled,
        Some(accesskit::Toggled::True)
    );
    assert_eq!(
        find(&seen, "gamescope").toggled,
        Some(accesskit::Toggled::False)
    );
    // A plain button is neither on nor off.
    assert_eq!(find(&seen, "save").toggled, None);

    // Activating the switch from the keyboard flips the reported state.
    cx.update(|window, cx| {
        gallery.update(cx, |g, cx| {
            assert!(g.focus.focus(&"gamescope".into(), window, cx));
        });
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        find(&seen_after(cx), "gamescope").toggled,
        Some(accesskit::Toggled::True)
    );
}

/// Redraws from an empty recorder, so the tree holds only what this frame draws.
fn seen_after(cx: &mut VisualTestContext) -> Vec<Seen> {
    cx.update(|window, cx| {
        snapshot::clear(cx);
        window.refresh();
    });
    cx.run_until_parked();
    seen(cx)
}

#[gpui::test]
fn actions_follow_whether_a_control_is_enabled(cx: &mut TestAppContext) {
    let (_, cx) = open(cx);
    let seen = seen(cx);
    let save = find(&seen, "save");
    assert!(
        save.clickable && save.focusable && !save.disabled,
        "{save:?}"
    );
    let launch = find(&seen, "launch");
    assert!(launch.disabled, "{launch:?}");
    assert!(!launch.clickable && !launch.focusable, "{launch:?}");
}

#[gpui::test]
fn the_live_regions_and_the_log_are_in_the_tree(cx: &mut TestAppContext) {
    let (gallery, cx) = open(cx);
    let seen = seen(cx);
    let polite = find(&seen, "live.polite");
    assert_eq!(polite.role, accesskit::Role::Status);
    assert_eq!(polite.live, accesskit::Live::Polite);
    assert!(polite.children.is_empty());
    let assertive = find(&seen, "live.assertive");
    assert_eq!(assertive.role, accesskit::Role::Alert);
    assert_eq!(assertive.live, accesskit::Live::Assertive);
    // Region nodes never take focus.
    assert!(!polite.focusable && !assertive.focusable);

    let log = find(&seen, "log");
    assert_eq!(log.role, accesskit::Role::Log);
    assert_eq!(log.name.as_deref(), Some("Launch log"));
    assert_eq!(log.children.len(), 4);
    for (role, row) in &log.children {
        assert_eq!(*role, accesskit::Role::Label);
        assert!(
            row.as_deref().is_some_and(|r| r.contains("presented")),
            "{row:?}"
        );
    }

    cx.update(|_, cx| {
        let announcer = gallery.read(cx).announcer.clone();
        assert_eq!(announcer.assertive(ASSERTIVE_MESSAGE, cx), Outcome::Shown);
    });
    let seen = seen_after(cx);
    assert_eq!(
        find(&seen, "live.assertive").children,
        [(accesskit::Role::Label, Some(ASSERTIVE_MESSAGE.to_owned()))]
    );
}

#[gpui::test]
fn the_gallery_log_rows_have_component_bounds(cx: &mut TestAppContext) {
    let (_, cx) = open(cx);
    // The gallery's shared rectangle map is filled by prepaint, after that frame's record call.
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let (update, keys) = cx.update(|_, cx| snapshot::tree(cx));
    let tree = Tree::new(update, true);
    let state = tree.state();
    let root = state.root();
    let log = keys
        .iter()
        .zip(root.children())
        .find(|((key, _), _)| key == "log")
        .map(|(_, node)| node)
        .expect("the gallery log");
    assert!(log.children().count() > 0);
    for row in log.children() {
        let bounds = row
            .raw_bounds()
            .expect("flat review needs Component bounds");
        assert!(bounds.width() > 0.0 && bounds.height() > 0.0, "{bounds:?}");
    }
}

#[gpui::test]
fn announcing_never_moves_focus(cx: &mut TestAppContext) {
    let (gallery, cx) = open(cx);
    cx.update(|window, cx| {
        gallery.update(cx, |g, cx| {
            assert!(g.focus.focus(&"announce.polite".into(), window, cx));
        });
    });
    cx.run_until_parked();
    let before = cx.update(|window, cx| window.focused(cx));
    assert!(before.is_some());

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    cx.update(|window, cx| {
        let g = gallery.read(cx);
        assert_eq!(
            g.announcer.current(Politeness::Polite, cx).map(|m| m.text),
            Some(POLITE_MESSAGE.to_owned())
        );
        assert_eq!(
            g.focus.zones().focused().map(|id| id.as_str().to_owned()),
            Some("announce.polite".to_owned())
        );
        assert_eq!(window.focused(cx), before);
    });
}

#[gpui::test]
fn a_burst_speaks_its_last_message_once_the_interval_passes(cx: &mut TestAppContext) {
    let (gallery, cx) = open(cx);
    let announcer = cx.update(|_, cx| gallery.read(cx).announcer.clone());
    cx.update(|_, cx| {
        assert_eq!(announcer.polite("1 of 3", cx), Outcome::Shown);
        assert_eq!(announcer.polite("2 of 3", cx), Outcome::Queued);
        assert_eq!(announcer.polite("3 of 3", cx), Outcome::Queued);
    });
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    let current = cx.update(|_, cx| announcer.current(Politeness::Polite, cx));
    assert_eq!(current.map(|m| m.text).as_deref(), Some("3 of 3"));

    // Expired after the clear delay, and then no timer is left running.
    cx.executor().advance_clock(Duration::from_secs(10));
    cx.run_until_parked();
    assert_eq!(
        cx.update(|_, cx| announcer.current(Politeness::Polite, cx)),
        None
    );
}

#[gpui::test]
fn a_dialog_is_a_named_modal_dialog_node(cx: &mut TestAppContext) {
    let (gallery, cx) = open(cx);
    cx.update(|_, cx| gallery.update(cx, |g, cx| g.open_dialog(cx)));
    let seen = seen_after(cx);
    let dialog = seen
        .iter()
        .find(|s| s.key.starts_with("overlay.") && s.key.ends_with(".dialog"))
        .unwrap_or_else(|| panic!("no dialog node in {seen:#?}"));
    assert_eq!(dialog.role, accesskit::Role::Dialog);
    assert_eq!(dialog.name.as_deref(), Some(DIALOG_LABEL));
    assert!(dialog.modal, "{dialog:?}");

    // Escape closes it, and its node leaves the tree.
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    let seen = seen_after(cx);
    assert!(
        !seen.iter().any(|s| s.key.ends_with(".dialog")),
        "{seen:#?}"
    );
}

#[gpui::test]
fn a_toast_speaks_through_the_announcer(cx: &mut TestAppContext) {
    let (gallery, cx) = open(cx);
    cx.update(|_, cx| {
        let overlays = gallery.read(cx).overlays.clone();
        overlays.toast(ToastSpec::success(TOAST_TITLE), cx);
    });
    cx.run_until_parked();
    let polite = cx.update(|_, cx| {
        gallery
            .read(cx)
            .announcer
            .current(Politeness::Polite, cx)
            .map(|m| m.text)
    });
    assert!(
        polite.as_deref().is_some_and(|t| t.contains(TOAST_TITLE)),
        "{polite:?}"
    );
}
