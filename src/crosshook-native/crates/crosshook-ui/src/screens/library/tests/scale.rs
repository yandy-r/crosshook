//! HiDPI layout regressions (YAN-876): the Library and its New Collection dialog drawn at
//! window scale factors 1, 1.5 and 2, at the Deck size and at the desk size.
//!
//! Each frame records the logical bounds of every observed widget (the toolbar, search, sort and
//! filter chips, the grid and its first card; the dialog surface, its name field and buttons).
//! Layout is in logical pixels, so the snapshot must not depend on the scale factor beyond device
//! pixel snapping, every widget must sit inside its container, and the shell must pick the same
//! layout structure at every scale.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use crosshook_widgets::overlay::MODAL_SURFACE;
use gpui::{px, size, Bounds, ElementId, Pixels, TestAppContext, VisualTestContext};

use super::collections::open_with_collections;
use super::*;
use crate::shell::layout::{Rect, ShellLayout};

/// The scale factors a HiDPI desktop commonly runs at; the first is the reference.
const SCALES: [f32; 3] = [1.0, 1.5, 2.0];
/// The Deck size (the acceptance size) and the desk size, in logical pixels.
const SIZES: [(f32, f32); 2] = [(1280.0, 800.0), (1440.0, 900.0)];
/// How much a widget's width or height may change between scales, in logical pixels: snapping
/// both edges to device pixels, plus a nested box's padding snapped on each side (a field's input
/// is 1.33 narrower at 1.5). A label that wraps or truncates changes it by far more.
const SIZE_DRIFT: f32 = 1.5;
/// How far a widget may move between scales, in logical pixels. Boxes in a row each snap their
/// width, so a widget drifts by up to half a device pixel per box before it: 2.33 at 1.5 for the
/// last of the Library's sort and filter chips. A wrapped row or a breakpoint flip moves a widget
/// by a row or a column.
const EDGE_DRIFT: f32 = 4.0;
/// Card selector (set on the grid's first card in debug builds).
const FIRST_CARD: &str = "library.first-card";

/// One frame's layout at one scale factor.
struct Frame {
    scale: f32,
    layout: ShellLayout,
    /// The container every widget must fit in: the page body or the dialog surface.
    container: Rect,
    /// Observed widgets by GPUI identity path, in logical pixels.
    widgets: BTreeMap<String, Bounds<Pixels>>,
    /// `(widget, viewport)`: widgets inside a scrolling viewport (another widget), which may run
    /// past its bottom edge but must start inside it and fit its width.
    scrolled: Vec<(&'static str, &'static str)>,
}

/// A readable, stable key for an observed widget: its identity path without view ids.
fn key(path: &[ElementId]) -> String {
    path.iter()
        .filter(|id| !matches!(id, ElementId::View(_)))
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("/")
}

fn rect(bounds: Bounds<Pixels>) -> Rect {
    Rect::new(
        f32::from(bounds.origin.x),
        f32::from(bounds.origin.y),
        f32::from(bounds.size.width),
        f32::from(bounds.size.height),
    )
}

fn contains(outer: Rect, inner: Rect) -> bool {
    // Float noise only: snapping keeps a child's edges on its parent's device pixels.
    const EPSILON: f32 = 0.01;
    inner.x >= outer.x - EPSILON
        && inner.y >= outer.y - EPSILON
        && inner.x + inner.w <= outer.x + outer.w + EPSILON
        && inner.y + inner.h <= outer.y + outer.h + EPSILON
}

/// Moves the window to a display with `scale` and draws a fresh frame.
fn rescale(cx: &mut VisualTestContext, scale: f32) {
    cx.simulate_scale_factor_change(scale);
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let drawn = cx.update(|window, _| window.scale_factor());
    assert_eq!(drawn, scale, "the window took the new scale factor");
}

/// The observed widgets whose identity path `keep` accepts; each must be drawn on screen.
fn observed(
    cx: &mut VisualTestContext,
    keep: impl Fn(&[ElementId]) -> bool,
) -> BTreeMap<String, Bounds<Pixels>> {
    let widgets = cx.update(|window, _| gpui_base::test_support::snapshots(window));
    let mut out = BTreeMap::new();
    for widget in widgets.into_iter().filter(|w| keep(w.path())) {
        let key = key(widget.path());
        assert!(widget.visible(), "{key} is not visible");
        assert!(
            out.insert(key.clone(), widget.bounds()).is_none(),
            "{key} is observed twice"
        );
    }
    out
}

fn layout(view: &Entity<Shell>, cx: &mut VisualTestContext) -> ShellLayout {
    view.read_with(cx, |shell, _| shell.layout())
        .expect("laid out")
}

fn is_library(path: &[ElementId]) -> bool {
    path.iter()
        .any(|id| matches!(id, ElementId::Name(name) if name.starts_with("library.")))
}

fn is_dialog(path: &[ElementId]) -> bool {
    path.iter()
        .any(|id| matches!(id, ElementId::NamedInteger(name, _) if name == "overlay-modal"))
}

/// The Library page: its observed controls inside the drawn page body, and its first card in
/// the grid (which scrolls: at the desk size the console drawer leaves it shorter than a card).
fn library_frame(view: &Entity<Shell>, cx: &mut VisualTestContext, scale: f32) -> Frame {
    rescale(cx, scale);
    let mut widgets = observed(cx, is_library);
    let card = cx
        .debug_bounds(FIRST_CARD)
        .expect("the first card is drawn");
    widgets.insert(FIRST_CARD.to_owned(), card);
    let container = view
        .read_with(cx, |shell, _| shell.drawn_body())
        .expect("the body is drawn");
    Frame {
        scale,
        layout: layout(view, cx),
        container,
        widgets,
        scrolled: vec![(FIRST_CARD, super::super::grid::GRID_ID)],
    }
}

/// The open dialog: its surface (compared like a widget) and its controls inside it.
fn dialog_frame(view: &Entity<Shell>, cx: &mut VisualTestContext, scale: f32) -> Frame {
    rescale(cx, scale);
    let mut widgets = observed(cx, is_dialog);
    let surface = cx
        .debug_bounds(MODAL_SURFACE)
        .expect("the dialog surface is drawn");
    widgets.insert(MODAL_SURFACE.to_owned(), surface);
    Frame {
        scale,
        layout: layout(view, cx),
        container: rect(surface),
        widgets,
        scrolled: Vec::new(),
    }
}

/// Checks every frame against the window, its container and the reference frame, and that the
/// `expected` widgets (key suffixes) are among those observed.
fn check(viewport: (f32, f32), frames: &[Frame], expected: &[&str]) {
    let window = Rect::new(0.0, 0.0, viewport.0, viewport.1);
    let reference = &frames[0];
    let mut text = String::new();
    for (key, bounds) in &reference.widgets {
        writeln!(text, "{key} {}", rect(*bounds)).unwrap();
    }
    for name in expected {
        assert!(
            reference.widgets.keys().any(|key| key.ends_with(name)),
            "{name} is not observed:\n{text}"
        );
    }
    for frame in frames {
        let at = format!("{}x{} @{}", viewport.0, viewport.1, frame.scale);
        assert_eq!(
            frame.layout, reference.layout,
            "{at}: the layout structure follows the scale factor"
        );
        assert!(
            contains(window, frame.container),
            "{at}: container {} leaves the window",
            frame.container
        );
        assert_eq!(
            frame.widgets.keys().collect::<Vec<_>>(),
            reference.widgets.keys().collect::<Vec<_>>(),
            "{at}: a different set of widgets is drawn"
        );
        for (key, bounds) in &frame.widgets {
            let drawn = rect(*bounds);
            match frame.scrolled.iter().find(|(widget, _)| widget == key) {
                Some((_, viewport)) => {
                    let viewport = rect(frame.widgets[*viewport]);
                    let top = Rect::new(drawn.x, drawn.y, drawn.w, 0.0);
                    assert!(
                        contains(viewport, top),
                        "{at}: {key} {drawn} does not start inside its viewport {viewport}"
                    );
                }
                None => assert!(
                    contains(frame.container, drawn),
                    "{at}: {key} {drawn} is clipped by its container {}",
                    frame.container
                ),
            }
            let base = rect(reference.widgets[key]);
            let moved = [
                (drawn.x, base.x),
                (drawn.y, base.y),
                (drawn.x + drawn.w, base.x + base.w),
                (drawn.y + drawn.h, base.y + base.h),
            ]
            .into_iter()
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f32, f32::max);
            let resized = (drawn.w - base.w).abs().max((drawn.h - base.h).abs());
            assert!(
                moved <= EDGE_DRIFT && resized <= SIZE_DRIFT,
                "{at}: {key} drawn {drawn}, {base} at {}x (moved {moved}, resized {resized})",
                reference.scale
            );
        }
    }
}

fn resize(cx: &mut VisualTestContext, (w, h): (f32, f32)) {
    cx.simulate_resize(size(px(w), px(h)));
    cx.run_until_parked();
}

#[gpui::test]
fn the_library_lays_out_the_same_at_every_scale_factor(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx, library_backend(), true);
    for viewport in SIZES {
        resize(cx, viewport);
        let frames: Vec<_> = SCALES
            .iter()
            .map(|&scale| library_frame(&view, cx, scale))
            .collect();
        check(
            viewport,
            &frames,
            &[
                super::super::toolbar::SEARCH_ID,
                super::super::toolbar::ADD_GAME_ID,
                "library.sort.recent",
                "library.filter.all",
                "library.view.grid",
                super::super::grid::GRID_ID,
                FIRST_CARD,
            ],
        );
    }
}

#[gpui::test]
fn the_new_collection_dialog_lays_out_the_same_at_every_scale_factor(cx: &mut TestAppContext) {
    let (view, cx, _) = open_with_collections(cx);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    focus(&view, cx, super::super::grid::GRID_ID);
    // Card menu → Add to collection… → New collection… (the last row, after an async read).
    cx.simulate_keystrokes("shift-f10 a enter");
    cx.run_until_parked();
    cx.simulate_keystrokes("end enter");
    cx.run_until_parked();
    cx.simulate_input("Racing");
    cx.run_until_parked();
    for viewport in SIZES {
        resize(cx, viewport);
        let frames: Vec<_> = SCALES
            .iter()
            .map(|&scale| dialog_frame(&view, cx, scale))
            .collect();
        check(
            viewport,
            &frames,
            &[
                MODAL_SURFACE,
                super::super::new_collection::NAME_FIELD,
                "cancel",
                super::super::new_collection::CONFIRM,
            ],
        );
    }
}
