use gpui::{
    div, px, Context, Entity, IntoElement, Modifiers, ParentElement as _, Render, Styled as _,
    TestAppContext, VisualTestContext, Window,
};

use super::{focused, keys, open};
use crate::focus::{A11y, FocusLayer, Focusable, Role, Zone};
use crate::form::tabs::{target, Move};
use crate::form::{Orientation, Tab, TabStrip};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    General,
    Launch,
    Trainer,
    Advanced,
}

/// A screen with a tab strip (Trainer disabled) and a Save button after it.
struct View {
    focus: FocusLayer,
    selected: Page,
    orientation: Orientation,
}

impl Render for View {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let this = cx.entity().downgrade();
        let tabs = vec![
            Tab::new(Page::General, "General"),
            Tab::new(Page::Launch, "Launch"),
            Tab::new(Page::Trainer, "Trainer").disabled(true),
            Tab::new(Page::Advanced, "Advanced"),
        ];
        let strip = TabStrip::new("profile", tabs, self.selected)
            .orientation(self.orientation)
            .on_select(move |page, _, cx| {
                let page = *page;
                this.update(cx, |view, cx| {
                    view.selected = page;
                    cx.notify();
                })
                .ok();
            })
            .build(&mut self.focus, window, cx);
        let save = Focusable::new(
            "save",
            Zone::Content,
            A11y::new(Role::Button, "Save"),
            div().w(px(80.)).h(px(30.)).child("Save"),
        )
        .build(&mut self.focus, window, cx);
        let root = div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(40.))
            .child(strip)
            .child(save);
        self.focus.install(root, |v: &mut View| &mut v.focus, cx)
    }
}

fn open_strip(
    cx: &mut TestAppContext,
    orientation: Orientation,
) -> (Entity<View>, &mut VisualTestContext) {
    open(cx, move |_, cx| View {
        focus: FocusLayer::new("t", cx),
        selected: Page::General,
        orientation,
    })
}

fn state(view: &Entity<View>, cx: &mut VisualTestContext) -> (Page, Option<String>) {
    let selected = view.read_with(cx, |v, _| v.selected);
    (selected, focused(view, cx, |v| &v.focus))
}

fn at(page: Page, id: &str) -> (Page, Option<String>) {
    (page, Some(id.to_owned()))
}

#[gpui::test]
fn horizontal_arrows_select_wrap_and_skip_disabled(cx: &mut TestAppContext) {
    let (view, cx) = open_strip(cx, Orientation::Horizontal);
    keys(cx, "tab");
    assert_eq!(state(&view, cx), at(Page::General, "profile.0"));
    keys(cx, "right");
    assert_eq!(state(&view, cx), at(Page::Launch, "profile.1"));
    keys(cx, "right");
    assert_eq!(state(&view, cx), at(Page::Advanced, "profile.3"));
    keys(cx, "right");
    assert_eq!(state(&view, cx), at(Page::General, "profile.0"));
    keys(cx, "left");
    assert_eq!(state(&view, cx), at(Page::Advanced, "profile.3"));
    keys(cx, "left");
    assert_eq!(state(&view, cx), at(Page::Launch, "profile.1"));
}

#[gpui::test]
fn home_and_end_go_to_the_edges(cx: &mut TestAppContext) {
    let (view, cx) = open_strip(cx, Orientation::Horizontal);
    keys(cx, "tab end");
    assert_eq!(state(&view, cx), at(Page::Advanced, "profile.3"));
    keys(cx, "home");
    assert_eq!(state(&view, cx), at(Page::General, "profile.0"));
}

#[gpui::test]
fn vertical_strip_uses_up_and_down(cx: &mut TestAppContext) {
    let (view, cx) = open_strip(cx, Orientation::Vertical);
    keys(cx, "tab down");
    assert_eq!(state(&view, cx), at(Page::Launch, "profile.1"));
    keys(cx, "down");
    assert_eq!(state(&view, cx), at(Page::Advanced, "profile.3"));
    keys(cx, "up up");
    assert_eq!(state(&view, cx), at(Page::General, "profile.0"));
}

#[gpui::test]
fn enter_and_click_select(cx: &mut TestAppContext) {
    let (view, cx) = open_strip(cx, Orientation::Horizontal);
    // With the selected tab disabled, the strip's Tab stop is its first enabled tab, which is
    // not selected yet; Enter selects it.
    view.update(cx, |v, _| v.selected = Page::Trainer);
    keys(cx, "tab");
    assert_eq!(state(&view, cx), at(Page::Trainer, "profile.0"));
    keys(cx, "enter");
    assert_eq!(state(&view, cx), at(Page::General, "profile.0"));

    let launch = cx.debug_bounds("tab:profile.1").expect("launch tab drawn");
    cx.simulate_click(launch.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| v.selected), Page::Launch);
}

#[gpui::test]
fn the_strip_is_one_tab_stop_on_the_selected_tab(cx: &mut TestAppContext) {
    let (view, cx) = open_strip(cx, Orientation::Horizontal);
    keys(cx, "tab right tab");
    assert_eq!(state(&view, cx), at(Page::Launch, "save"));
    // Shift+Tab (and Tab) enter the strip on the selected tab, not its first or last one.
    keys(cx, "shift-tab");
    assert_eq!(state(&view, cx), at(Page::Launch, "profile.1"));
    keys(cx, "shift-tab");
    assert_eq!(state(&view, cx), at(Page::Launch, "save"));
    keys(cx, "tab");
    assert_eq!(state(&view, cx), at(Page::Launch, "profile.1"));
}

#[test]
fn targets_wrap_and_skip_disabled_tabs() {
    let enabled = [true, false, true, true];
    assert_eq!(target(&enabled, Some(0), Move::By(1)), Some(2));
    assert_eq!(target(&enabled, Some(3), Move::By(1)), Some(0));
    assert_eq!(target(&enabled, Some(0), Move::By(-1)), Some(3));
    assert_eq!(target(&enabled, None, Move::Last), Some(3));
    assert_eq!(target(&[false, true, false], None, Move::First), Some(1));
    assert_eq!(target(&[false, false], Some(0), Move::By(1)), None);
}
