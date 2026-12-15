//! End to end: a real [`Split`] whose host forwards committed changes to a [`PrefsWriter`] backed
//! by a counting fake settings sink, driven by simulated mouse events. Proves the acceptance
//! criterion "no settings write during a drag; exactly one at drag end".

use std::collections::BTreeMap;

use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::split::{Axis, Split, SplitLimits, SplitModel, SplitState};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, point, px, size, AppContext as _, Bounds, Context, Entity, IntoElement, Modifiers,
    MouseButton, ParentElement as _, Pixels, Point, Render, Styled as _, TestAppContext,
    VisualTestContext, Window, WindowBounds, WindowOptions,
};

use super::{panes, runtime, state, Recorder, SHORT};
use crate::bridge::pane_prefs::PaneState;
use crate::bridge::prefs_writer::PrefsWriter;

const PANE: &str = "editor";
const LIMITS: SplitLimits = SplitLimits {
    min: 200,
    max: 600,
    default: 320,
    collapse_threshold: 120,
    step: 16,
};
const Y: f32 = 300.0;

/// A host view: one split that persists only committed changes, as screens do.
struct Host {
    focus: FocusLayer,
    split: Entity<SplitState>,
    writer: PrefsWriter,
}

impl Render for Host {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let writer = self.writer.clone();
        let split = Split::new(PANE, &self.split, Axis::Horizontal)
            .on_change(move |change, _, _| {
                if change.committed {
                    writer.save_pane(
                        PANE,
                        PaneState {
                            size: change.size,
                            collapsed: change.collapsed,
                        },
                    );
                }
            })
            .first(div().size_full())
            .second(div().size_full())
            .build(&mut self.focus, window, cx);
        let root = div().size_full().child(split);
        self.focus
            .install(root, |host: &mut Host| &mut host.focus, cx)
    }
}

fn open(cx: &mut TestAppContext, writer: PrefsWriter) -> &mut VisualTestContext {
    cx.update(|cx| {
        gpui_component::init(cx);
        Theme::set_global(Theme::default(), cx);
        crosshook_widgets::focus::bind_keys(cx);
        crosshook_widgets::split::bind_keys(cx);
    });
    let saved = writer.pane(PANE);
    let model = SplitModel::restore(
        LIMITS,
        saved.map(|s| s.size),
        saved.is_some_and(|s| s.collapsed),
    );
    let window = cx.update(|cx| {
        let bounds = Bounds {
            origin: gpui::Point::default(),
            size: size(px(1000.0), px(700.0)),
        };
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |_, cx| {
                cx.new(|cx| Host {
                    focus: FocusLayer::new("pane-prefs", cx),
                    split: cx.new(|_| SplitState::new(model)),
                    writer,
                })
            },
        )
        .expect("open window")
    });
    let cx = VisualTestContext::from_window(window.into(), cx).into_mut();
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    cx
}

fn at(x: f32) -> Point<Pixels> {
    point(px(x), px(Y))
}

fn handle_x(cx: &mut VisualTestContext) -> f32 {
    let bounds = cx
        .debug_bounds("split-handle:editor")
        .expect("handle drawn");
    f32::from(bounds.origin.x) + f32::from(bounds.size.width) / 2.0
}

#[gpui::test]
fn a_drag_writes_nothing_until_release_then_exactly_once(cx: &mut TestAppContext) {
    let rt = runtime();
    let recorder = Recorder::default();
    let writer = PrefsWriter::spawn_with(recorder.write(), rt.handle(), BTreeMap::new(), SHORT);
    let cx = open(cx, writer.clone());

    let x = handle_x(cx);
    cx.simulate_mouse_move(at(x), None, Modifiers::none());
    cx.simulate_mouse_down(at(x), MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    for dx in [20.0, 40.0, 60.0, 76.0] {
        cx.simulate_mouse_move(at(x + dx), MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
    }
    // Longer than the debounce: a write queued mid-drag would have landed by now.
    std::thread::sleep(SHORT * 4);
    assert_eq!(recorder.count(), 0, "no settings write during the drag");
    assert_eq!(writer.pane(PANE), None);

    cx.simulate_mouse_up(at(x + 76.0), MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    recorder.wait_for_count(1);
    assert_eq!(
        recorder.batches()[0].panes,
        panes(&[(PANE, state(396, false))]),
        "one write holding the final size"
    );
    std::thread::sleep(SHORT * 4);
    assert_eq!(recorder.count(), 1, "exactly one write per drag");
    assert_eq!(writer.pane(PANE), Some(state(396, false)));
}
