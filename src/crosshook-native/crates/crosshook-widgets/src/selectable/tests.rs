//! `#[gpui::test]` tests: selection by mouse and keyboard through the real keymap, copy through a
//! recording `on_copy` (the shell's mock clipboard), a 5,000-line copy from a virtualized log,
//! and a reduced-motion snapshot of the widgets this module ships with.

use std::cell::RefCell;
use std::fmt::Write as _;
use std::rc::Rc;

use gpui::{
    div, point, px, AppContext as _, Context, InteractiveElement as _, IntoElement, Modifiers,
    MouseButton, ParentElement as _, Pixels, Point, Render, SharedString, Styled as _,
    TestAppContext, VisualTestContext, Window, WindowHandle,
};

use super::{bind_keys, SelectableText, SelectableTextState};
use crate::focus::{self, FocusLayer};
use crate::overlay::{self, Overlays};
use crate::r#virtual::{self, LogChunk, LogView, LogViewState};
use crate::skeleton::Skeleton;
use crate::theme::{Theme, ThemeOptions};

const PREVIEW: &str = "WINEPREFIX=/games/pfx\nproton run game.exe\n日本語 🎮 done";

enum Body {
    Text,
    Log(LogViewState),
    /// Selectable text over skeletons, for the snapshot.
    Gallery,
}

struct Harness {
    focus: FocusLayer,
    body: Body,
    state: SelectableTextState,
    text: SharedString,
    copied: Rc<RefCell<Vec<String>>>,
    overlays: Overlays,
}

impl Render for Harness {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let copied = self.copied.clone();
        let text = |h: &mut Harness, window: &mut Window, cx: &mut Context<Harness>| {
            SelectableText::new("preview", "Launch preview", h.text.clone(), &h.state)
                .on_copy(move |text, _, _| copied.borrow_mut().push(text))
                .context_menu(&h.overlays)
                .build(&mut h.focus, window, cx)
        };
        let body = match &self.body {
            Body::Text => text(self, window, cx),
            Body::Log(state) => {
                let state = state.clone();
                let copied = self.copied.clone();
                LogView::new("log", "Launch log", &state)
                    .on_copy(move |text, _, _| copied.borrow_mut().push(text))
                    .build(&mut self.focus, window, cx)
            }
            Body::Gallery => {
                let text = text(self, window, cx);
                let theme = Theme::global(cx).clone();
                // Each skeleton sits in a row so its probe measures the skeleton, not a
                // stretched wrapper.
                let probe = |name: &'static str, skeleton| {
                    div()
                        .flex()
                        .child(div().debug_selector(move || name.into()).child(skeleton))
                };
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(text)
                    .child(probe(
                        "skeleton-block",
                        Skeleton::block("b")
                            .size(px(120.), px(180.))
                            .build(&theme, cx),
                    ))
                    .child(probe(
                        "skeleton-line",
                        Skeleton::line("l").width(px(240.)).build(&theme, cx),
                    ))
                    .child(probe(
                        "skeleton-card",
                        Skeleton::card("c")
                            .width(px(240.))
                            .lines(2)
                            .build(&theme, cx),
                    ))
                    .into_any_element()
            }
        };
        let mut root = div()
            .size_full()
            .p(px(20.))
            .child(div().h(px(300.)).child(body));
        if let Some(layers) = self.overlays.render(&mut self.focus, window, cx) {
            root = root.child(layers);
        }
        let root = self.focus.install(root, |h: &mut Harness| &mut h.focus, cx);
        self.overlays.install(root, cx)
    }
}

type Opened = (
    WindowHandle<Harness>,
    VisualTestContext,
    Rc<RefCell<Vec<String>>>,
    SelectableTextState,
);

fn open(cx: &mut TestAppContext, body: Body, theme: ThemeOptions) -> Opened {
    let copied: Rc<RefCell<Vec<String>>> = Rc::default();
    let state = SelectableTextState::default();
    let (window_copied, window_state) = (copied.clone(), state.clone());
    let window = cx.update(|cx| {
        focus::bind_keys(cx);
        r#virtual::bind_keys(cx);
        overlay::bind_keys(cx);
        bind_keys(cx);
        cx.set_reduce_motion(theme.reduced_motion);
        Theme::set_global(Theme::new(theme), cx);
        cx.open_window(Default::default(), |window, cx| {
            cx.new(|cx| {
                let overlays = Overlays::new(cx);
                overlays.attach(window, cx, |h: &mut Harness| &mut h.focus);
                Harness {
                    focus: FocusLayer::new("test", cx),
                    body,
                    state: window_state,
                    text: PREVIEW.into(),
                    copied: window_copied,
                    overlays,
                }
            })
        })
        .expect("open window")
    });
    cx.run_until_parked();
    let visual = VisualTestContext::from_window(window.into(), cx);
    (window, visual, copied, state)
}

fn keys(window: WindowHandle<Harness>, cx: &mut TestAppContext, keys: &str) {
    cx.simulate_keystrokes(window.into(), keys);
    cx.run_until_parked();
}

/// The window position of the middle of the character at byte `offset`, from the last layout.
fn at(state: &SelectableTextState, offset: usize) -> Point<Pixels> {
    let inner = state.0.borrow();
    let layout = inner.layout.as_ref().expect("drawn");
    let start = layout.position_for_index(offset).expect("offset on screen");
    point(start.x + px(1.), start.y + layout.line_height() / 2.0)
}

fn copied(log: &Rc<RefCell<Vec<String>>>) -> Vec<String> {
    log.borrow().clone()
}

#[gpui::test]
fn a_drag_selects_and_ctrl_c_copies_the_exact_text(cx: &mut TestAppContext) {
    let (window, mut visual, log, state) = open(cx, Body::Text, ThemeOptions::default());
    // From "proton" to just before " game.exe".
    let from = PREVIEW.find("proton").unwrap();
    let to = PREVIEW.find(" game.exe").unwrap();
    visual.simulate_mouse_down(at(&state, from), MouseButton::Left, Modifiers::default());
    visual.simulate_mouse_move(
        at(&state, from + 3),
        MouseButton::Left,
        Modifiers::default(),
    );
    visual.simulate_mouse_move(at(&state, to), MouseButton::Left, Modifiers::default());
    visual.simulate_mouse_up(at(&state, to), MouseButton::Left, Modifiers::default());
    assert_eq!(state.selected_text().as_deref(), Some("proton run"));

    // The click focused the text, so Ctrl+C reaches it.
    keys(window, cx, "ctrl-c");
    assert_eq!(copied(&log), ["proton run"]);
}

#[gpui::test]
fn shift_click_extends_from_the_anchor(cx: &mut TestAppContext) {
    let (_, mut visual, _, state) = open(cx, Body::Text, ThemeOptions::default());
    visual.simulate_click(at(&state, 0), Modifiers::default());
    assert_eq!(state.selected_text(), None, "a click places a caret");
    let end = PREVIEW.find('\n').unwrap();
    visual.simulate_click(at(&state, end), Modifiers::shift());
    assert_eq!(
        state.selected_text().as_deref(),
        Some("WINEPREFIX=/games/pfx")
    );
}

#[gpui::test]
fn shift_arrows_and_select_all_work_from_the_keyboard(cx: &mut TestAppContext) {
    let (window, _, log, state) = open(cx, Body::Text, ThemeOptions::default());
    keys(window, cx, "tab");
    keys(window, cx, "ctrl-c");
    assert!(copied(&log).is_empty(), "nothing selected, nothing copied");

    keys(
        window,
        cx,
        "shift-right shift-right shift-right shift-right",
    );
    assert_eq!(state.selected_text().as_deref(), Some("WINE"));
    keys(window, cx, "shift-left");
    assert_eq!(state.selected_text().as_deref(), Some("WIN"));
    keys(window, cx, "shift-down");
    assert_eq!(
        state.selected_text().as_deref(),
        Some("WINEPREFIX=/games/pfx\npro"),
        "Shift+Down extends to the same column on the next line"
    );
    keys(window, cx, "shift-end");
    assert_eq!(state.selected_text().as_deref(), Some(PREVIEW));
    keys(window, cx, "shift-home");
    assert_eq!(state.selected_text(), None);

    keys(window, cx, "ctrl-a ctrl-c");
    assert_eq!(copied(&log), [PREVIEW], "multi-byte text is copied exactly");
}

#[gpui::test]
fn the_context_menu_copies_the_selection_or_selects_all(cx: &mut TestAppContext) {
    let (window, _, log, state) = open(cx, Body::Text, ThemeOptions::default());
    keys(window, cx, "tab");
    // Nothing selected: the menu offers only Select all.
    keys(window, cx, "shift-f10 enter");
    assert_eq!(state.selected_text().as_deref(), Some(PREVIEW));
    assert!(copied(&log).is_empty(), "selecting copies nothing");
    // With a selection, Copy comes first.
    keys(window, cx, "shift-f10 enter");
    assert_eq!(copied(&log), [PREVIEW]);
}

#[gpui::test]
fn shift_down_onto_a_shorter_line_stops_at_its_end(cx: &mut TestAppContext) {
    let (window, _, _, state) = open(cx, Body::Text, ThemeOptions::default());
    window
        .update(cx, |h, _, cx| {
            h.text = "a long first line\nshort\nend".into();
            cx.notify();
        })
        .unwrap();
    cx.run_until_parked();
    keys(window, cx, "tab");
    state.select(10, 10);
    keys(window, cx, "shift-down");
    assert_eq!(state.selected_text().as_deref(), Some("st line\nshort"));
    keys(window, cx, "shift-down");
    assert_eq!(
        state.selected_text().as_deref(),
        Some("st line\nshort\nend")
    );
    keys(window, cx, "shift-down");
    assert_eq!(
        state.selected_text().as_deref(),
        Some("st line\nshort\nend"),
        "past the last line: the end of the text"
    );
}

#[gpui::test]
fn a_drag_keeps_following_the_pointer_outside_the_text(cx: &mut TestAppContext) {
    let (_, mut visual, _, state) = open(cx, Body::Text, ThemeOptions::default());
    let from = PREVIEW.find("proton").unwrap();
    let outside = point(px(900.), px(290.));
    visual.simulate_mouse_down(at(&state, from), MouseButton::Left, Modifiers::default());
    visual.simulate_mouse_move(
        at(&state, from + 2),
        MouseButton::Left,
        Modifiers::default(),
    );
    visual.simulate_mouse_move(outside, MouseButton::Left, Modifiers::default());
    assert_eq!(
        state.selected_text().as_deref(),
        Some(&PREVIEW[from..]),
        "below the text: to its end"
    );
    visual.simulate_mouse_up(outside, MouseButton::Left, Modifiers::default());
    assert!(
        !state.0.borrow().dragging,
        "a release anywhere ends the drag"
    );
    visual.simulate_mouse_move(at(&state, 0), None, Modifiers::default());
    assert_eq!(state.selected_text().as_deref(), Some(&PREVIEW[from..]));
}

#[gpui::test]
fn a_selection_is_clamped_when_the_text_shrinks(cx: &mut TestAppContext) {
    let (window, _, _, state) = open(cx, Body::Text, ThemeOptions::default());
    state.select_all();
    window
        .update(cx, |h, _, cx| {
            h.text = "short".into();
            cx.notify();
        })
        .unwrap();
    cx.run_until_parked();
    assert_eq!(state.selected_text().as_deref(), Some("short"));
}

/// Copying 5,000 selected lines of a virtualized log reads them from the ring buffer: the copy is
/// exact and only the rows in view are ever built.
#[gpui::test]
fn five_thousand_selected_log_lines_copy_exactly_without_rendering_them(cx: &mut TestAppContext) {
    let log = LogViewState::default();
    let (window, _, log_copies, _) = open(cx, Body::Log(log.clone()), ThemeOptions::default());
    let lines: Vec<String> = (0..5_000).map(|i| format!("line {i} — ✓ ok")).collect();
    log.push(LogChunk::Lines(lines.clone()));
    window.update(cx, |_, _, cx| cx.notify()).unwrap();
    cx.run_until_parked();

    // Focus the log, then select everything and copy.
    keys(window, cx, "tab ctrl-a ctrl-c");
    assert_eq!(
        copied(&log_copies),
        [lines.join("\n")],
        "exact, through on_copy"
    );
    assert_eq!(
        cx.read_from_clipboard(),
        None,
        "the owner's seam got the copy, not gpui's clipboard"
    );
    let visible = log.list().visible_range();
    assert!(
        visible.len() < 100,
        "only the rows in view are built, not 5,000: {visible:?}"
    );
}

const SNAPSHOT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/snapshots/selectable_skeleton_reduced.txt"
);

/// Under reduced motion the gallery lays out the same, draws static skeletons and requests no
/// frames. A regression shows up as a diff in `tests/snapshots/selectable_skeleton_reduced.txt`.
#[gpui::test]
fn reduced_motion_snapshot_matches(cx: &mut TestAppContext) {
    let reduced = ThemeOptions {
        reduced_motion: true,
        ..ThemeOptions::default()
    };
    let (window, mut visual, _, state) = open(cx, Body::Gallery, reduced);
    keys(window, cx, "tab ctrl-a");

    let mut out = String::from("# reduced motion\n");
    let focus_items = window
        .update(cx, |h, _, _| h.focus.registry().frame().items.clone())
        .unwrap();
    for item in focus_items {
        let r = item.rect;
        writeln!(
            out,
            "{:<16} {:?} {:>6.1} {:>6.1} {:>6.1}x{:<6.1}",
            item.id.as_str(),
            item.a11y.role,
            r.x,
            r.y,
            r.width,
            r.height
        )
        .unwrap();
    }
    for selector in ["skeleton-block", "skeleton-line", "skeleton-card"] {
        let b = visual.debug_bounds(selector).expect(selector);
        writeln!(
            out,
            "{selector:<16} {:>6.1} {:>6.1} {:>6.1}x{:<6.1}",
            f32::from(b.origin.x),
            f32::from(b.origin.y),
            f32::from(b.size.width),
            f32::from(b.size.height)
        )
        .unwrap();
    }
    writeln!(out, "selection        {:?}", state.selection().range()).unwrap();
    let frames = crate::test_support::pump_for(window, cx, std::time::Duration::from_secs(1));
    writeln!(out, "frames/1s        {frames}").unwrap();

    if std::env::var_os("UPDATE_SELECTABLE_SNAPSHOTS").is_some() {
        std::fs::write(SNAPSHOT, &out).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(SNAPSHOT)
        .expect("missing snapshot; run with UPDATE_SELECTABLE_SNAPSHOTS=1 and review it");
    assert!(
        expected == out,
        "reduced-motion snapshot changed; review the diff and rerun with \
         UPDATE_SELECTABLE_SNAPSHOTS=1\n{out}"
    );
}
