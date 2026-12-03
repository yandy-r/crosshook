//! A [`Select`] in a window whose root view attached [`Overlays`]: its list opens as a list box
//! in the overlay focus zone (keyboard, gamepad actions, mouse, inside a modal, inside a scroll
//! container) and is announced as one.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use accesskit_consumer::Tree;
use gpui::{
    accesskit, div, point, px, AppContext as _, Context, Entity, InteractiveElement as _,
    IntoElement, Modifiers, ParentElement as _, Render, ScrollHandle,
    StatefulInteractiveElement as _, Styled as _, TestAppContext, VisualTestContext, Window,
};

use super::{focused, keys, open as open_window};
use crate::a11y::snapshot::{self, Recorder};
use crate::focus::layer::{Activate, NextZone, PrevZone};
use crate::focus::{A11y, FocusDown, FocusId, FocusLayer, Focusable, ModalZone, Rect, Role, Zone};
use crate::form::{Select, SelectOption, SelectState};
use crate::overlay::{DismissOverlayBack, ModalSpec, Overlays};

/// Proton versions; "Proton 8" is disabled.
fn protons() -> Vec<SelectOption<&'static str>> {
    vec![
        SelectOption::new("p9", "Proton 9"),
        SelectOption::new("p8", "Proton 8").disabled(true),
        SelectOption::new("ge", "GE-Proton"),
        SelectOption::new("exp", "Experimental"),
        SelectOption::new("p7", "Proton 7"),
    ]
}

type Changes = Rc<RefCell<Vec<&'static str>>>;

struct View {
    focus: FocusLayer,
    overlays: Overlays,
    state: Entity<SelectState>,
    value: Rc<RefCell<Option<&'static str>>>,
    changes: Changes,
    disabled: Rc<Cell<bool>>,
    /// Draws the select below a spacer in a scroll container scrolled by this much.
    scrolled: Option<f32>,
    scroll: ScrollHandle,
}

fn build_select(
    id: &'static str,
    state: &Entity<SelectState>,
    value: &Rc<RefCell<Option<&'static str>>>,
    changes: &Changes,
    disabled: bool,
    layer: &mut FocusLayer,
    window: &mut Window,
    cx: &mut gpui::App,
) -> gpui::AnyElement {
    let current = *value.borrow();
    let (store, changes) = (value.clone(), changes.clone());
    Select::new(id, state, protons(), current.as_ref())
        .label("Proton version")
        .disabled(disabled)
        .on_change(move |v, _, _| {
            *store.borrow_mut() = Some(*v);
            changes.borrow_mut().push(*v);
        })
        .build(layer, window, cx)
}

impl Render for View {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let select = build_select(
            "runner",
            &self.state,
            &self.value,
            &self.changes,
            self.disabled.get(),
            &mut self.focus,
            window,
            cx,
        );
        let next = Focusable::new(
            "next",
            Zone::Content,
            A11y::new(Role::Button, "Next"),
            div().h(px(40.)).child("Next"),
        )
        .build(&mut self.focus, window, cx);
        let body = div()
            .p(px(20.))
            .child(div().w(px(240.)).child(select))
            .child(next);
        let body = match self.scrolled {
            Some(_) => div()
                .id("scroller")
                .h(px(400.))
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .child(div().h(px(600.)))
                .child(body)
                .child(div().h(px(600.)))
                .into_any_element(),
            None => body.into_any_element(),
        };
        let mut root = div().size_full().child(body);
        if let Some(layers) = self.overlays.render(&mut self.focus, window, cx) {
            root = root.child(layers);
        }
        let root = self.focus.install(root, |v: &mut View| &mut v.focus, cx);
        self.overlays.install(root, cx)
    }
}

fn open_with<'a>(
    cx: &'a mut TestAppContext,
    value: Option<&'static str>,
    scrolled: Option<f32>,
) -> (Entity<View>, &'a mut VisualTestContext) {
    cx.update(crate::overlay::bind_keys);
    let (view, cx) = open_window(cx, move |window, cx| {
        let overlays = Overlays::new(cx);
        overlays.attach(window, cx, |v: &mut View| &mut v.focus);
        View {
            focus: FocusLayer::new("t", cx),
            overlays,
            state: cx.new(|_| SelectState::new()),
            value: Rc::new(RefCell::new(value)),
            changes: Rc::default(),
            disabled: Rc::default(),
            scrolled,
            scroll: ScrollHandle::new(),
        }
    });
    if let Some(offset) = scrolled {
        view.update(cx, |v, cx| {
            v.scroll.set_offset(point(px(0.), px(-offset)));
            cx.notify();
        });
        cx.run_until_parked();
    }
    (view, cx)
}

fn open_view<'a>(
    cx: &'a mut TestAppContext,
    value: Option<&'static str>,
) -> (Entity<View>, &'a mut VisualTestContext) {
    open_with(cx, value, None)
}

fn layer(v: &View) -> &FocusLayer {
    &v.focus
}

fn depth(view: &Entity<View>, cx: &mut VisualTestContext) -> usize {
    view.read_with(cx, |v, cx| v.overlays.depth(cx))
}

fn is_open(view: &Entity<View>, cx: &mut VisualTestContext) -> bool {
    view.read_with(cx, |v, cx| v.state.read(cx).is_open())
}

fn changes(view: &Entity<View>, cx: &mut VisualTestContext) -> Vec<&'static str> {
    view.read_with(cx, |v, _| v.changes.borrow().clone())
}

/// The focused id; panics unless it is an option of an open list, whose index it returns.
fn focused_option(view: &Entity<View>, cx: &mut VisualTestContext) -> usize {
    let id = focused(view, cx, layer).expect("an option holds focus");
    assert!(id.starts_with("overlay."), "{id} is in the overlay zone");
    let (_, index) = id
        .rsplit_once(".option-")
        .unwrap_or_else(|| panic!("{id} is a list option"));
    index.parse().expect("an option index")
}

/// The overlay prefix (`overlay.<n>.`) of the focused option.
fn option_prefix(view: &Entity<View>, cx: &mut VisualTestContext) -> String {
    let id = focused(view, cx, layer).expect("an option holds focus");
    let (prefix, _) = id.rsplit_once("option-").expect("a list option");
    prefix.to_owned()
}

fn gpui_focused(view: &Entity<View>, cx: &mut VisualTestContext, id: &str) -> bool {
    let id = FocusId::new(id.to_owned());
    cx.update(|window, cx| view.update(cx, |v, cx| v.focus.handle(&id, cx).is_focused(window)))
}

fn rect_of(view: &Entity<View>, cx: &mut VisualTestContext, id: &str) -> Rect {
    let id = FocusId::new(id.to_owned());
    view.read_with(cx, |v, _| {
        v.focus.registry().frame().get(&id).map(|i| i.rect)
    })
    .unwrap_or_else(|| panic!("{id} registered a rect"))
}

fn click(cx: &mut VisualTestContext, rect: Rect) {
    let center = point(
        px(rect.x + rect.width / 2.0),
        px(rect.y + rect.height / 2.0),
    );
    cx.simulate_click(center, Modifiers::none());
    cx.run_until_parked();
}

fn dispatch(cx: &mut VisualTestContext, action: impl gpui::Action) {
    cx.dispatch_action(action);
    cx.run_until_parked();
}

fn assert_closed_on_trigger(view: &Entity<View>, cx: &mut VisualTestContext) {
    assert_eq!(depth(view, cx), 0, "the list closed");
    assert!(!is_open(view, cx));
    assert_eq!(focused(view, cx, layer).as_deref(), Some("runner"));
    assert!(
        gpui_focused(view, cx, "runner"),
        "gpui focus is back on the trigger"
    );
}

#[gpui::test]
fn the_keyboard_opens_the_list_in_the_overlay_zone_and_picks(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx, None);
    keys(cx, "tab enter");
    assert_eq!(depth(&view, cx), 1, "the list is an overlay");
    assert!(is_open(&view, cx));
    assert!(!super::drawn(cx, "select-list:runner"), "no inline list");
    assert_eq!(
        focused_option(&view, cx),
        0,
        "focus moved to the first option"
    );

    keys(cx, "down");
    assert_eq!(
        focused_option(&view, cx),
        2,
        "Down skips the disabled option"
    );
    keys(cx, "enter");
    assert_eq!(changes(&view, cx), ["ge"]);
    assert_closed_on_trigger(&view, cx);
}

#[gpui::test]
fn the_list_opens_on_the_selected_option_and_home_end_and_letters_move(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx, Some("exp"));
    keys(cx, "tab space");
    assert_eq!(focused_option(&view, cx), 3, "opens on the selected option");
    keys(cx, "end");
    assert_eq!(focused_option(&view, cx), 4);
    keys(cx, "home");
    assert_eq!(focused_option(&view, cx), 0);
    keys(cx, "g");
    assert_eq!(focused_option(&view, cx), 2, "a letter jumps by label");
    keys(cx, "enter");
    assert_eq!(changes(&view, cx), ["ge"]);
}

#[gpui::test]
fn escape_and_tab_close_without_a_change_and_return_focus(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx, Some("ge"));
    keys(cx, "tab enter down escape");
    assert!(changes(&view, cx).is_empty());
    assert_closed_on_trigger(&view, cx);

    keys(cx, "enter down tab");
    assert!(changes(&view, cx).is_empty(), "Tab picks nothing");
    assert_closed_on_trigger(&view, cx);

    keys(cx, "enter shift-tab");
    assert_closed_on_trigger(&view, cx);
}

#[gpui::test]
fn picking_the_selected_option_reports_no_change(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx, Some("ge"));
    keys(cx, "tab enter enter");
    assert!(changes(&view, cx).is_empty());
    assert_closed_on_trigger(&view, cx);
}

#[gpui::test]
fn the_gamepad_moves_picks_and_backs_out_and_lb_rb_stay_in_the_list(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx, None);
    keys(cx, "tab");
    dispatch(cx, Activate);
    assert_eq!(depth(&view, cx), 1, "A opens the list");
    assert_eq!(focused_option(&view, cx), 0);

    dispatch(cx, NextZone);
    assert_eq!(focused_option(&view, cx), 0, "RB does not leave the list");
    dispatch(cx, PrevZone);
    assert_eq!(focused_option(&view, cx), 0, "LB does not leave the list");
    assert_eq!(depth(&view, cx), 1);

    dispatch(cx, FocusDown);
    assert_eq!(
        focused_option(&view, cx),
        2,
        "the D-pad skips the disabled option"
    );
    dispatch(cx, Activate);
    assert_eq!(changes(&view, cx), ["ge"], "A picks");
    assert_closed_on_trigger(&view, cx);

    dispatch(cx, Activate);
    assert_eq!(focused_option(&view, cx), 2, "reopens on the new selection");
    dispatch(cx, DismissOverlayBack);
    assert_eq!(changes(&view, cx), ["ge"], "B picks nothing");
    assert_closed_on_trigger(&view, cx);
}

#[gpui::test]
fn a_click_opens_picks_and_a_second_trigger_click_only_closes(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx, None);
    let trigger = rect_of(&view, cx, "runner");
    click(cx, trigger);
    assert_eq!(depth(&view, cx), 1, "a click opens the list");
    let prefix = option_prefix(&view, cx);

    click(cx, trigger);
    assert_eq!(
        depth(&view, cx),
        0,
        "a click on the trigger closes the list"
    );
    assert!(!is_open(&view, cx), "and does not reopen it");
    assert_eq!(focused(&view, cx, layer).as_deref(), Some("runner"));

    click(cx, trigger);
    let prefix_now = option_prefix(&view, cx);
    assert_ne!(prefix, prefix_now, "a fresh overlay");
    let option = rect_of(&view, cx, &format!("{prefix_now}option-3"));
    click(cx, option);
    assert_eq!(changes(&view, cx), ["exp"]);
    assert_closed_on_trigger(&view, cx);
}

#[gpui::test]
fn a_press_elsewhere_closes_the_list_and_focuses_what_was_pressed(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx, None);
    keys(cx, "tab enter");
    let next = rect_of(&view, cx, "next");
    click(cx, next);
    assert_eq!(depth(&view, cx), 0);
    assert!(!is_open(&view, cx));
    assert!(changes(&view, cx).is_empty());
    assert_eq!(focused(&view, cx, layer).as_deref(), Some("next"));
}

#[gpui::test]
fn disabling_the_select_closes_its_list(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx, None);
    keys(cx, "tab enter");
    assert_eq!(depth(&view, cx), 1);
    view.update(cx, |v, cx| {
        v.disabled.set(true);
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(depth(&view, cx), 0);
    assert!(!is_open(&view, cx));
}

#[gpui::test]
fn the_list_opens_below_the_trigger_inside_a_scroll_container(cx: &mut TestAppContext) {
    let (view, cx) = open_with(cx, None, Some(500.0));
    let trigger = rect_of(&view, cx, "runner");
    assert!(
        trigger.y < 400.0,
        "the scrolled select is in view: {trigger:?}"
    );
    keys(cx, "tab enter");
    let prefix = option_prefix(&view, cx);
    let first = rect_of(&view, cx, &format!("{prefix}option-0"));
    assert!(
        first.y >= trigger.y + trigger.height - 1.0,
        "the list is below the trigger: {first:?} vs {trigger:?}"
    );
    assert!(
        (first.x - trigger.x).abs() < 16.0,
        "aligned with the trigger"
    );
    // The surface is at least the trigger's width; its rows sit inside its padding.
    assert!(
        first.width >= trigger.width - 32.0,
        "at least the trigger's width"
    );
    keys(cx, "escape");
    assert_closed_on_trigger(&view, cx);
}

/// A Select inside a modal: its list stacks above the modal and Escape closes one layer at a time.
#[gpui::test]
fn the_list_stacks_above_a_modal_and_returns_focus_inside_it(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx, None);
    keys(cx, "tab");
    let inner: Changes = Rc::default();
    let (state, value) = cx.update(|_, cx| (cx.new(|_| SelectState::new()), Rc::default()));
    let opened = cx.update(|_, cx| {
        let overlays = view.read(cx).overlays.clone();
        let changes = inner.clone();
        overlays.open_modal(
            ModalSpec::new("Settings"),
            move |mcx, focus, window, cx| {
                focus.with_modal_scope(ModalZone::Overlay, mcx.layer, |focus| {
                    build_select("inner", &state, &value, &changes, false, focus, window, cx)
                })
            },
            cx,
        )
    });
    assert!(opened.is_some());
    super::redraw(&view, cx);
    assert_eq!(focused(&view, cx, layer).as_deref(), Some("inner"));

    keys(cx, "enter");
    assert_eq!(depth(&view, cx), 2, "the list stacks above the modal");
    assert_eq!(focused_option(&view, cx), 0);
    dispatch(cx, NextZone);
    assert_eq!(focused_option(&view, cx), 0, "RB stays in the list");
    keys(cx, "down enter");
    assert_eq!(*inner.borrow(), ["ge"]);
    assert_eq!(depth(&view, cx), 1, "the modal stays open");
    assert_eq!(focused(&view, cx, layer).as_deref(), Some("inner"));
    assert!(gpui_focused(&view, cx, "inner"));

    keys(cx, "enter escape");
    assert_eq!(depth(&view, cx), 1, "Escape closes only the list");
    assert_eq!(focused(&view, cx, layer).as_deref(), Some("inner"));
    keys(cx, "escape");
    assert_eq!(depth(&view, cx), 0, "the next Escape closes the modal");
    assert_eq!(focused(&view, cx, layer).as_deref(), Some("runner"));
}

/// What a screen reader learns about one recorded node.
#[derive(Debug, PartialEq)]
struct Seen {
    role: accesskit::Role,
    name: Option<String>,
    expanded: Option<bool>,
    selected: Option<bool>,
}

fn seen(cx: &mut VisualTestContext, key: &str) -> Option<Seen> {
    let (update, keys) = cx.update(|_, cx| snapshot::tree(cx));
    let index = keys.iter().position(|(k, _)| k == key)?;
    let tree = Tree::new(update, true);
    let state = tree.state();
    let node = state.root().children().nth(index)?;
    Some(Seen {
        role: node.role(),
        name: node.label(),
        expanded: node.data().is_expanded(),
        selected: node.is_selected(),
    })
}

#[gpui::test]
fn the_open_list_is_announced_as_a_list_box_with_its_selected_option(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(Recorder::default()));
    let (view, cx) = open_view(cx, Some("ge"));
    keys(cx, "tab");
    assert_eq!(
        seen(cx, "runner").map(|s| (s.role, s.name, s.expanded)),
        Some((
            accesskit::Role::ComboBox,
            Some("Proton version".into()),
            Some(false)
        ))
    );

    keys(cx, "enter");
    let prefix = option_prefix(&view, cx);
    assert_eq!(
        seen(cx, "runner").and_then(|s| s.expanded),
        Some(true),
        "the trigger is expanded while the list is open"
    );
    let list = seen(cx, &format!("{prefix}listbox")).expect("the list box was recorded");
    assert_eq!(list.role, accesskit::Role::ListBox);
    assert_eq!(list.name.as_deref(), Some("Proton version"));
    assert_eq!(
        seen(cx, &format!("{prefix}option-2")),
        Some(Seen {
            role: accesskit::Role::ListBoxOption,
            name: Some("GE-Proton".into()),
            expanded: None,
            selected: Some(true),
        })
    );
    assert_eq!(
        seen(cx, &format!("{prefix}option-0")).and_then(|s| s.selected),
        Some(false)
    );

    keys(cx, "escape");
    assert_eq!(seen(cx, "runner").and_then(|s| s.expanded), Some(false));
}
