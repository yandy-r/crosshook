//! Simulator tests for [`super::Split`]: a headless window driven by real mouse, touch and key
//! events through the real keymap (focus layer + split bindings). The host's "settings sink" is a
//! counting closure on `on_change`, so the tests prove what would be persisted and when.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    div, prelude::FluentBuilder as _, px, size, AppContext as _, Bounds, Context, Entity,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _, TestAppContext,
    VisualTestContext, Window, WindowBounds, WindowOptions,
};

use super::{Axis, SizedPane, Split, SplitChange, SplitLimits, SplitModel, SplitState};
use crate::focus::{A11y, FocusLayer, Focusable, Role, Zone};
use crate::theme::Theme;

mod a11y;
mod fit;
mod gallery;
mod keyboard;
mod pointer;

/// The demo split's limits: 200..=600 px, default 320, collapses below 120, 16 px steps.
pub(super) const LIMITS: SplitLimits = SplitLimits {
    min: 200,
    max: 600,
    default: 320,
    collapse_threshold: 120,
    step: 16,
};

/// The window size every test uses.
pub(super) const WINDOW: (f32, f32) = (1000.0, 700.0);
/// The height of the button row above the split.
pub(super) const TOP: f32 = 40.0;
pub(super) const HANDLE_ID: &str = "demo.handle";

/// A root view: a button above a split whose panes each hold a button. Every change the split
/// reports lands in `sink`.
pub(super) struct Harness {
    pub focus: FocusLayer,
    pub split: Entity<SplitState>,
    pub axis: Axis,
    pub sized: SizedPane,
    pub sink: Rc<RefCell<Vec<SplitChange>>>,
    /// An occluding element drawn over everything at `[x, y, width, height]` (window pixels),
    /// standing in for a popover or dialog.
    pub overlay: Option<[f32; 4]>,
}

impl Harness {
    /// The committed changes so far: what the host would have persisted.
    pub fn committed(&self) -> Vec<SplitChange> {
        self.sink
            .borrow()
            .iter()
            .copied()
            .filter(|c| c.committed)
            .collect()
    }

    pub fn live(&self) -> usize {
        self.sink.borrow().iter().filter(|c| !c.committed).count()
    }
}

fn button(id: &'static str, label: &'static str) -> Focusable {
    Focusable::new(
        id,
        Zone::Content,
        A11y::new(Role::Button, label),
        div().w(px(120.)).h(px(32.)).child(label),
    )
    .on_activate(|_, _| {})
}

impl Render for Harness {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let top = button("top", "Top").build(&mut self.focus, window, cx);
        let first = button("first.button", "First").build(&mut self.focus, window, cx);
        let second = button("second.button", "Second").build(&mut self.focus, window, cx);
        let sink = self.sink.clone();
        let split = Split::new("demo", &self.split, self.axis)
            .sized(self.sized)
            .label("Demo width")
            .on_change(move |change, _, _| sink.borrow_mut().push(change))
            .first(div().size_full().child(first))
            .second(div().size_full().child(second))
            .build(&mut self.focus, window, cx);
        let overlay = self.overlay.map(|[x, y, w, h]| {
            div()
                .id("overlay")
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(w))
                .h(px(h))
                .occlude()
        });
        let root = div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .child(div().h(px(TOP)).flex_none().child(top))
            .child(div().flex_1().min_h(px(0.)).child(split))
            .when_some(overlay, gpui::ParentElement::child);
        self.focus.install(root, |h: &mut Harness| &mut h.focus, cx)
    }
}

/// Installs GPUI Kit, the theme and every key binding the app installs.
pub(super) fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        Theme::set_global(Theme::default(), cx);
        crate::focus::bind_keys(cx);
        super::bind_keys(cx);
    });
}

/// Opens a [`WINDOW`]-sized harness on `model` and draws it twice (the first frame registers the
/// focusables).
pub(super) fn open(
    cx: &mut TestAppContext,
    axis: Axis,
    sized: SizedPane,
    model: SplitModel,
) -> (Entity<Harness>, &mut VisualTestContext) {
    open_in(cx, WINDOW, axis, sized, model)
}

/// [`open`] in a `(width, height)` window.
pub(super) fn open_in(
    cx: &mut TestAppContext,
    window_size: (f32, f32),
    axis: Axis,
    sized: SizedPane,
    model: SplitModel,
) -> (Entity<Harness>, &mut VisualTestContext) {
    init(cx);
    let window = cx.update(|cx| {
        let bounds = Bounds {
            origin: gpui::Point::default(),
            size: size(px(window_size.0), px(window_size.1)),
        };
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |_, cx| {
                cx.new(|cx| Harness {
                    focus: FocusLayer::new("split", cx),
                    split: cx.new(|_| SplitState::new(model)),
                    axis,
                    sized,
                    sink: Rc::default(),
                    overlay: None,
                })
            },
        )
        .expect("open window")
    });
    let view = window.root(cx).expect("harness view");
    let cx = VisualTestContext::from_window(window.into(), cx).into_mut();
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    (view, cx)
}

/// The default horizontal harness, first pane sized, at the default size.
pub(super) fn open_default(cx: &mut TestAppContext) -> (Entity<Harness>, &mut VisualTestContext) {
    open(
        cx,
        Axis::Horizontal,
        SizedPane::First,
        SplitModel::new(LIMITS),
    )
}

/// Sends `keys` (space-separated keystrokes) and settles.
pub(super) fn keys(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
}

/// The focus layer's focused id.
pub(super) fn focused(view: &Entity<Harness>, cx: &mut VisualTestContext) -> Option<String> {
    view.read_with(cx, |h, _| {
        h.focus.zones().focused().map(|id| id.as_str().to_owned())
    })
}

/// The split's `(size, collapsed, drawn size)`.
pub(super) fn model(view: &Entity<Harness>, cx: &mut VisualTestContext) -> (u32, bool, u32) {
    view.read_with(cx, |h, cx| {
        let model = *h.split.read(cx).model();
        (model.size(), model.collapsed(), model.drawn_size())
    })
}

/// Tabs until the handle is focused.
pub(super) fn focus_handle(view: &Entity<Harness>, cx: &mut VisualTestContext) {
    for _ in 0..6 {
        if focused(view, cx).as_deref() == Some(HANDLE_ID) {
            return;
        }
        keys(cx, "tab");
    }
    panic!("Tab never reached the handle");
}

/// A drawn element's `(x, y, width, height)`, or `None` when it was not drawn.
pub(super) fn rect(cx: &mut VisualTestContext, selector: &'static str) -> Option<[f32; 4]> {
    cx.debug_bounds(selector).map(|b| {
        [
            f32::from(b.origin.x),
            f32::from(b.origin.y),
            f32::from(b.size.width),
            f32::from(b.size.height),
        ]
    })
}
