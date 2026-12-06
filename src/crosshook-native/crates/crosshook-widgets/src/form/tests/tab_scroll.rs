//! [`TabScroll`]: a horizontal strip narrower than its tabs scrolls sideways and keeps the tab
//! the user moved to in view, without fighting a scroll the user made themselves.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    div, point, px, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    Pixels, Render, ScrollDelta, ScrollEvent, Styled as _, TestAppContext, VisualTestContext,
    Window,
};

use super::{focused, keys, open};
use crate::focus::{A11y, FocusLayer, Focusable, Role, Zone};
use crate::form::{Tab, TabScroll, TabStrip};

const PAGES: [&str; 6] = [
    "General",
    "Launch",
    "Trainer",
    "Environment",
    "Gamescope",
    "Offline",
];
/// The tabs' debug selectors (`tab:<prefix>.<index>`).
const TABS: [&str; 6] = [
    "tab:pages.0",
    "tab:pages.1",
    "tab:pages.2",
    "tab:pages.3",
    "tab:pages.4",
    "tab:pages.5",
];

/// A Before button, a 160 px column holding the strip, and nothing else. The root counts the
/// wheel events that reach it, as the page around a real strip would scroll on them.
struct View {
    focus: FocusLayer,
    selected: usize,
    scroll: TabScroll,
    page_wheels: Rc<Cell<usize>>,
    /// The strip's column width; `None` fills the window.
    column: Option<f32>,
}

impl Render for View {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let before = Focusable::new(
            "before",
            Zone::Content,
            A11y::new(Role::Button, "Before"),
            div().w(px(80.)).h(px(30.)).child("Before"),
        )
        .build(&mut self.focus, window, cx);
        let this = cx.entity().downgrade();
        let tabs = PAGES
            .iter()
            .enumerate()
            .map(|(index, label)| Tab::new(index, *label))
            .collect();
        let strip = TabStrip::new("pages", tabs, self.selected)
            .scroll(&self.scroll)
            .on_select(move |&page, _, cx| {
                this.update(cx, |view, cx| {
                    view.selected = page;
                    cx.notify();
                })
                .ok();
            })
            .build(&mut self.focus, window, cx);
        let page_wheels = self.page_wheels.clone();
        let root = div()
            .on_scroll(move |_, _, _| page_wheels.set(page_wheels.get() + 1))
            .size_full()
            .flex()
            .flex_col()
            .gap(px(20.))
            .child(before)
            .child(match self.column {
                Some(width) => div().w(px(width)).child(strip),
                None => div().w_full().child(strip),
            });
        self.focus.install(root, |v: &mut View| &mut v.focus, cx)
    }
}

fn open_strip(cx: &mut TestAppContext) -> (Entity<View>, &mut VisualTestContext) {
    open_strip_in(cx, Some(160.))
}

fn open_strip_in(
    cx: &mut TestAppContext,
    column: Option<f32>,
) -> (Entity<View>, &mut VisualTestContext) {
    open(cx, move |_, cx| View {
        focus: FocusLayer::new("t", cx),
        selected: 0,
        scroll: TabScroll::default(),
        page_wheels: Rc::default(),
        column,
    })
}

fn offset(view: &Entity<View>, cx: &mut VisualTestContext) -> f32 {
    view.read_with(cx, |v, _| f32::from(v.scroll.handle().offset().x))
}

fn max_offset(view: &Entity<View>, cx: &mut VisualTestContext) -> f32 {
    view.read_with(cx, |v, _| f32::from(v.scroll.handle().max_offset().x))
}

/// The tab's left and right edges in the window and the strip's visible left and right.
fn edges(cx: &mut VisualTestContext, index: usize) -> ((Pixels, Pixels), (Pixels, Pixels)) {
    let tab = cx.debug_bounds(TABS[index]).expect("tab drawn");
    let strip = cx.debug_bounds("tabs:pages").expect("strip drawn");
    ((tab.left(), tab.right()), (strip.left(), strip.right()))
}

fn assert_visible(cx: &mut VisualTestContext, index: usize) {
    let ((left, right), (start, end)) = edges(cx, index);
    assert!(
        left >= start - px(0.5) && right <= end + px(0.5),
        "tab {index} {left:?}..{right:?} must be visible in {start:?}..{end:?}"
    );
}

/// Scrolls over the strip by `(dx, dy)`: shift+wheel arrives as `dx`.
fn wheel(cx: &mut VisualTestContext, (dx, dy): (f32, f32)) {
    let strip = cx.debug_bounds("tabs:pages").expect("strip drawn");
    cx.simulate_event(ScrollEvent {
        position: strip.origin + point(px(5.), px(5.)),
        delta: ScrollDelta::Pixels(point(px(dx), px(dy))),
        ..Default::default()
    });
    cx.run_until_parked();
}

#[gpui::test]
fn the_arrows_scroll_the_tab_they_move_to_into_view(cx: &mut TestAppContext) {
    let (view, cx) = open_strip(cx);
    assert!(
        max_offset(&view, cx) > 0.0,
        "the tabs are wider than the column"
    );
    assert_eq!(offset(&view, cx), 0.0);
    keys(cx, "tab tab end");
    assert_eq!(focused(&view, cx, |v| &v.focus).as_deref(), Some("pages.5"));
    assert!(
        offset(&view, cx) < 0.0,
        "the strip scrolled to the last tab"
    );
    assert_visible(cx, 5);
    keys(cx, "left");
    assert_visible(cx, 4);
    keys(cx, "home");
    assert_eq!(offset(&view, cx), 0.0);
    assert_visible(cx, 0);
}

#[gpui::test]
fn shift_wheel_scrolls_the_strip_and_a_repaint_keeps_the_user_s_offset(cx: &mut TestAppContext) {
    let (view, cx) = open_strip(cx);
    let page_wheels = view.read_with(cx, |v, _| v.page_wheels.clone());
    // A plain vertical wheel is the page's, not the strip's.
    wheel(cx, (0.0, -60.0));
    assert_eq!(offset(&view, cx), 0.0, "a vertical wheel leaves the strip");
    assert_eq!(page_wheels.get(), 1, "the vertical wheel reached the page");
    wheel(cx, (-60.0, 0.0));
    let scrolled = offset(&view, cx);
    assert!(scrolled < 0.0, "shift+wheel scrolled the strip sideways");
    assert_eq!(
        page_wheels.get(),
        1,
        "the strip kept the horizontal scroll from the page"
    );
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert_eq!(offset(&view, cx), scrolled, "a repaint does not snap back");
}

#[gpui::test]
fn tabbing_onto_a_scrolled_away_selected_tab_reveals_it(cx: &mut TestAppContext) {
    let (view, cx) = open_strip(cx);
    // Select the last tab, then leave the strip and wheel back to its start.
    keys(cx, "tab tab end shift-tab");
    assert_eq!(focused(&view, cx, |v| &v.focus).as_deref(), Some("before"));
    wheel(cx, (1000.0, 0.0));
    assert_eq!(offset(&view, cx), 0.0);
    // Tab enters on the selected tab (the roving stop), which comes back into view.
    keys(cx, "tab");
    assert_eq!(focused(&view, cx, |v| &v.focus).as_deref(), Some("pages.5"));
    assert_visible(cx, 5);
}

#[gpui::test]
fn a_selection_made_elsewhere_is_scrolled_into_view(cx: &mut TestAppContext) {
    let (view, cx) = open_strip(cx);
    view.update(cx, |view, cx| {
        view.selected = 4;
        cx.notify();
    });
    cx.run_until_parked();
    assert_visible(cx, 4);
}

#[gpui::test]
fn shrinking_the_window_reveals_the_focused_tab(cx: &mut TestAppContext) {
    let (view, cx) = open_strip_in(cx, None);
    cx.simulate_resize(gpui::size(px(1600.), px(400.)));
    cx.run_until_parked();
    keys(cx, "tab tab end");
    assert_eq!(focused(&view, cx, |v| &v.focus).as_deref(), Some("pages.5"));
    assert_eq!(offset(&view, cx), 0.0, "the strip fits the wide window");
    cx.simulate_resize(gpui::size(px(200.), px(400.)));
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert_visible(cx, 5);
}

#[gpui::test]
fn shift_wheel_at_either_end_of_the_strip_does_not_scroll_the_page(cx: &mut TestAppContext) {
    let (view, cx) = open_strip(cx);
    let page_wheels = view.read_with(cx, |v, _| v.page_wheels.clone());
    // At the start, a shift+wheel toward the start has nowhere to go.
    wheel(cx, (60.0, 0.0));
    assert_eq!(offset(&view, cx), 0.0);
    assert_eq!(page_wheels.get(), 0, "the page never saw it at the start");
    // Scroll to the end, then keep going.
    wheel(cx, (-1000.0, 0.0));
    let end = offset(&view, cx);
    assert!(end < 0.0, "the strip reached its end");
    for _ in 0..3 {
        wheel(cx, (-60.0, 0.0));
    }
    assert_eq!(offset(&view, cx), end, "the strip stays at its end");
    assert_eq!(page_wheels.get(), 0, "the page never saw it at the end");
}
