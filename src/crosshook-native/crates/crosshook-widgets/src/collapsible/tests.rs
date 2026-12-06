//! [`CollapsibleSection`] in a headless window: toggling by click and keys, collapsed controls
//! out of the Tab order and the accessibility tree, the expanded state on the header's node, and
//! focus kept when a section collapses.

use accesskit_consumer::Tree;
use gpui::{
    accesskit, div, Context, Entity, IntoElement, Modifiers, MouseButton, ParentElement as _,
    Render, Styled as _, TestAppContext, VisualTestContext, Window,
};

use super::{CollapsibleSection, Disclosure};
use crate::a11y::snapshot::{self, Recorder};
use crate::focus::FocusLayer;
use crate::form::tests::{drawn, focused, keys, open, redraw};
use crate::form::Checkbox;

const SECTION: &str = "adv";

/// A check box, a section holding two check boxes, and a check box after it.
struct View {
    focus: FocusLayer,
    section: Disclosure,
    toggles: Vec<bool>,
    /// Whether the section is told which ids its body holds.
    holds: bool,
}

fn checkbox(
    id: &'static str,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut gpui::App,
) -> gpui::AnyElement {
    Checkbox::new(id, id)
        .on_change(|_, _, _| {})
        .build(focus, window, cx)
}

impl Render for View {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let before = checkbox("before", &mut self.focus, window, cx);
        let this = cx.entity().downgrade();
        let body_ids = ["adv.nested", "adv.args"];
        let mut section = CollapsibleSection::new(SECTION, "Advanced");
        if self.holds {
            section = section.body_holds(|id| id.as_str().starts_with("adv."));
        }
        let section = section
            .expanded(self.section.latched(false))
            .on_toggle(move |next, _, cx| {
                this.update(cx, |view, cx| {
                    view.toggles.push(next);
                    view.section.set(next);
                    cx.notify();
                })
                .ok();
            })
            // The body borrows this frame's data: the closure need not be `'static`.
            .body(|focus, window, cx| {
                div()
                    .flex()
                    .flex_col()
                    .children(body_ids.iter().map(|id| checkbox(id, focus, window, cx)))
                    .into_any_element()
            })
            .build(&mut self.focus, window, cx);
        let after = checkbox("after", &mut self.focus, window, cx);
        let root = div()
            .size_full()
            .flex()
            .flex_col()
            .child(before)
            .child(section)
            .child(after);
        self.focus.install(root, |v: &mut View| &mut v.focus, cx)
    }
}

fn open_view(cx: &mut TestAppContext) -> (Entity<View>, &mut VisualTestContext) {
    cx.update(|cx| cx.set_global(Recorder::default()));
    open(cx, |_, cx| View {
        focus: FocusLayer::new("t", cx),
        section: Disclosure::new(),
        toggles: Vec::new(),
        holds: true,
    })
}

fn focus_on(view: &Entity<View>, cx: &mut VisualTestContext) -> Option<String> {
    focused(view, cx, |v| &v.focus)
}

/// The header's and the body's nodes as a screen reader sees them after a fresh frame:
/// `(key, role, name, expanded)`.
fn tree(
    cx: &mut VisualTestContext,
) -> Vec<(String, accesskit::Role, Option<String>, Option<bool>)> {
    cx.update(|window, cx| {
        snapshot::clear(cx);
        window.refresh();
    });
    cx.run_until_parked();
    let (update, keys) = cx.update(|_, cx| snapshot::tree(cx));
    let tree = Tree::new(update, true);
    let state = tree.state();
    keys.into_iter()
        .zip(state.root().children())
        .map(|((key, _), node)| (key, node.role(), node.label(), node.data().is_expanded()))
        .collect()
}

#[gpui::test]
fn a_collapsed_section_draws_only_its_header(cx: &mut TestAppContext) {
    let (_view, cx) = open_view(cx);
    assert!(drawn(cx, "collapsible:adv"));
    assert!(!drawn(cx, "collapsible-open:adv"));
    assert!(!drawn(cx, "collapsible-body:adv"));
    assert!(!drawn(cx, "checkbox:adv.nested"));
}

#[gpui::test]
fn enter_and_space_toggle_and_the_header_keeps_focus(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx);
    keys(cx, "tab tab");
    assert_eq!(focus_on(&view, cx).as_deref(), Some(SECTION));

    // Enter is also the controller's A: the shell sends `GamepadIntent::Confirm` as Enter.
    keys(cx, "enter");
    assert!(drawn(cx, "collapsible-open:adv"));
    assert!(drawn(cx, "checkbox:adv.nested"));
    assert_eq!(focus_on(&view, cx).as_deref(), Some(SECTION));

    keys(cx, "space");
    assert!(!drawn(cx, "collapsible-body:adv"));
    assert_eq!(focus_on(&view, cx).as_deref(), Some(SECTION));
    assert_eq!(view.read_with(cx, |v, _| v.toggles.clone()), [true, false]);
}

#[gpui::test]
fn collapsed_controls_are_no_tab_stops(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx);
    keys(cx, "tab tab tab");
    assert_eq!(
        focus_on(&view, cx).as_deref(),
        Some("after"),
        "the body is skipped"
    );

    keys(cx, "shift-tab enter tab");
    assert_eq!(
        focus_on(&view, cx).as_deref(),
        Some("adv.nested"),
        "an open body's controls follow the header"
    );
    keys(cx, "tab tab");
    assert_eq!(focus_on(&view, cx).as_deref(), Some("after"));
}

#[gpui::test]
fn clicks_toggle_and_the_header_takes_focus_from_a_body_control(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx);
    let header = cx
        .debug_bounds("collapsible:adv")
        .expect("header drawn")
        .center();
    cx.simulate_click(header, Modifiers::none());
    cx.run_until_parked();
    assert!(drawn(cx, "collapsible-body:adv"));

    // Focus a control inside the body, then collapse it with the mouse.
    keys(cx, "tab");
    assert_eq!(focus_on(&view, cx).as_deref(), Some("adv.nested"));
    let header = cx
        .debug_bounds("collapsible:adv")
        .expect("header drawn")
        .center();
    cx.simulate_mouse_down(header, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(header, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    redraw(&view, cx);
    assert!(!drawn(cx, "checkbox:adv.nested"));
    assert_eq!(
        focus_on(&view, cx).as_deref(),
        Some(SECTION),
        "focus stays on the header"
    );
}

/// Focuses a body control, then collapses the section from outside (as the gamescope body does
/// when "enabled" turns off) and returns where focus went.
fn focus_after_an_owner_collapse(
    view: &Entity<View>,
    cx: &mut VisualTestContext,
) -> Option<String> {
    keys(cx, "tab tab enter tab");
    assert_eq!(focus_on(view, cx).as_deref(), Some("adv.nested"));
    view.update(cx, |v, cx| {
        v.section.set(false);
        cx.notify();
    });
    cx.run_until_parked();
    redraw(view, cx);
    focus_on(view, cx)
}

#[gpui::test]
fn an_owner_collapse_hands_focus_back_to_the_header(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx);
    assert_eq!(
        focus_after_an_owner_collapse(&view, cx).as_deref(),
        Some(SECTION)
    );
    assert!(!drawn(cx, "checkbox:adv.nested"));
}

#[gpui::test]
fn without_body_ids_the_focus_layer_still_repairs_focus(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx);
    view.update(cx, |v, _| v.holds = false);
    let now = focus_after_an_owner_collapse(&view, cx);
    assert!(
        now.as_deref().is_some_and(|id| !id.starts_with("adv.")),
        "focus moved onto a drawn control, not into the void: {now:?}"
    );
}

#[gpui::test]
fn the_header_reports_its_name_and_expanded_state(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx);
    let collapsed = tree(cx);
    let header = collapsed
        .iter()
        .find(|n| n.0 == SECTION)
        .expect("header node");
    assert_eq!(header.1, accesskit::Role::Button);
    assert_eq!(
        header.2.as_deref(),
        Some("Advanced"),
        "read as given, not uppercase"
    );
    assert_eq!(header.3, Some(false));
    assert!(
        collapsed.iter().all(|n| !n.0.starts_with("adv.")),
        "collapsed controls are not in the tree: {collapsed:?}"
    );

    view.update(cx, |v, cx| {
        v.section.set(true);
        cx.notify();
    });
    cx.run_until_parked();
    let expanded = tree(cx);
    let header = expanded
        .iter()
        .find(|n| n.0 == SECTION)
        .expect("header node");
    assert_eq!(header.3, Some(true));
    assert!(expanded.iter().any(|n| n.0 == "adv.nested"));
}

#[gpui::test]
fn a_toggle_shows_the_body_on_its_own_frame_and_asks_for_no_animation(cx: &mut TestAppContext) {
    let (_view, cx) = open_view(cx);
    keys(cx, "tab tab enter");
    assert!(drawn(cx, "collapsible-body:adv"));
    let requested = cx.update(gpui::Window::simulate_next_frame);
    cx.run_until_parked();
    assert_eq!(requested, 0, "nothing animates, so no frame is asked for");
}

/// YAN-3231: AccessKit's AT-SPI adapter maps no expanded state, so a toggle is
/// spoken through the window's announcer: "Advanced expanded", then
/// "Advanced collapsed".
#[gpui::test]
fn a_toggle_is_announced_through_the_installed_announcer(cx: &mut TestAppContext) {
    use crate::a11y::{install_expanded_announcer, Announcer};
    use crate::overlay::Politeness;

    let announcer = cx.update(|cx| {
        let announcer = Announcer::new(cx);
        install_expanded_announcer(&announcer, cx);
        announcer
    });
    let (view, cx) = open_view(cx);
    keys(cx, "tab tab");
    assert_eq!(focus_on(&view, cx).as_deref(), Some(SECTION));
    let spoken = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| announcer.current(Politeness::Polite, cx).map(|m| m.text))
    };
    keys(cx, "enter");
    assert_eq!(spoken(cx).as_deref(), Some("Advanced expanded"));
    keys(cx, "enter");
    // The polite region shows one message at a time: the next waits its turn.
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(10));
    cx.run_until_parked();
    assert_eq!(spoken(cx).as_deref(), Some("Advanced collapsed"));
}
