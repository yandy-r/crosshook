use gpui::{
    div, point, px, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render,
    ScrollDelta, ScrollEvent, Styled as _, TestAppContext, VisualTestContext, Window,
};

use super::{focused, keys, open, redraw, type_text};
use crate::focus::{A11y, FocusLayer, Focusable, Role, Zone};
use crate::form::{NumberInput, NumberInputState, NumberSpec};
use crate::theme::{Theme, ThemeOptions};

/// A screen with one number field (0..=100) and a Save button after it. `changes` records every
/// `on_change`, which also updates `value` the way a form would.
struct View {
    focus: FocusLayer,
    number: Entity<NumberInputState>,
    value: f64,
    changes: Vec<f64>,
}

impl Render for View {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let this = cx.entity().downgrade();
        let field = NumberInput::new(
            "count",
            &self.number,
            self.value,
            NumberSpec::integer(0.0, 100.0),
        )
        .label("Count")
        .on_change(move |value, _, cx| {
            this.update(cx, |view, cx| {
                view.value = value;
                view.changes.push(value);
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
            .child(div().w(px(240.)).child(field))
            .child(save);
        self.focus.install(root, |v: &mut View| &mut v.focus, cx)
    }
}

fn open_number(cx: &mut TestAppContext, value: f64) -> (Entity<View>, &mut VisualTestContext) {
    open(cx, move |window, cx| View {
        focus: FocusLayer::new("t", cx),
        number: cx.new(|cx| NumberInputState::new(window, cx)),
        value,
        changes: Vec::new(),
    })
}

/// The field's text, the screen's value and every reported change.
fn read(view: &Entity<View>, cx: &mut VisualTestContext) -> (String, f64, Vec<f64>) {
    view.read_with(cx, |v, cx| {
        (
            v.number.read(cx).text(cx).to_string(),
            v.value,
            v.changes.clone(),
        )
    })
}

#[gpui::test]
fn typed_digits_commit_the_clamped_value_on_enter_and_blur(cx: &mut TestAppContext) {
    let (view, cx) = open_number(cx, 5.0);
    assert_eq!(read(&view, cx).0, "5");
    keys(cx, "tab");
    assert_eq!(focused(&view, cx, |v| &v.focus).as_deref(), Some("count"));

    keys(cx, "backspace");
    type_text(cx, "42");
    assert!(read(&view, cx).2.is_empty(), "typing alone does not commit");
    keys(cx, "enter");
    assert_eq!(read(&view, cx), ("42".into(), 42.0, vec![42.0]));

    keys(cx, "backspace backspace");
    type_text(cx, "250");
    keys(cx, "tab");
    assert_eq!(focused(&view, cx, |v| &v.focus).as_deref(), Some("save"));
    assert_eq!(read(&view, cx), ("100".into(), 100.0, vec![42.0, 100.0]));
}

#[gpui::test]
fn unparsable_text_reverts_without_a_change(cx: &mut TestAppContext) {
    let (view, cx) = open_number(cx, 5.0);
    keys(cx, "tab backspace");
    type_text(cx, "abc");
    keys(cx, "enter");
    assert_eq!(read(&view, cx), ("5".into(), 5.0, vec![]));
}

#[gpui::test]
fn up_and_down_step_and_stop_at_the_bounds(cx: &mut TestAppContext) {
    let (view, cx) = open_number(cx, 99.0);
    keys(cx, "tab up");
    assert_eq!(read(&view, cx), ("100".into(), 100.0, vec![100.0]));
    keys(cx, "up");
    assert_eq!(read(&view, cx), ("100".into(), 100.0, vec![100.0]));
    keys(cx, "down down");
    assert_eq!(
        read(&view, cx),
        ("98".into(), 98.0, vec![100.0, 99.0, 98.0])
    );
    assert_eq!(focused(&view, cx, |v| &v.focus).as_deref(), Some("count"));
}

#[gpui::test]
fn stepping_from_typed_text_snaps_on_the_stepping_side(cx: &mut TestAppContext) {
    let (view, cx) = open_number(cx, 5.0);
    keys(cx, "tab backspace");
    type_text(cx, "2.6");
    keys(cx, "up");
    assert_eq!(read(&view, cx), ("3".into(), 3.0, vec![3.0]));
    keys(cx, "backspace");
    type_text(cx, "2.4");
    keys(cx, "down");
    assert_eq!(read(&view, cx), ("2".into(), 2.0, vec![3.0, 2.0]));
}

#[gpui::test]
fn an_outside_change_replaces_the_typed_text(cx: &mut TestAppContext) {
    let (view, cx) = open_number(cx, 5.0);
    keys(cx, "tab backspace");
    type_text(cx, "7");
    view.update(cx, |v, _| v.value = 20.0);
    redraw(&view, cx);
    assert_eq!(read(&view, cx).0, "20");
    keys(cx, "enter");
    assert_eq!(read(&view, cx), ("20".into(), 20.0, vec![]));
}

#[gpui::test]
fn the_wheel_steps_while_focused(cx: &mut TestAppContext) {
    let (view, cx) = open_number(cx, 10.0);
    let position = cx
        .debug_bounds("number:count")
        .expect("field drawn")
        .center();
    let wheel = |cx: &mut VisualTestContext, y: f32| {
        cx.simulate_event(ScrollEvent {
            position,
            delta: ScrollDelta::Lines(point(0., y)),
            ..Default::default()
        });
        cx.run_until_parked();
    };
    wheel(cx, 1.0);
    assert_eq!(
        read(&view, cx).1,
        10.0,
        "an unfocused field ignores the wheel"
    );

    keys(cx, "tab");
    wheel(cx, 1.0);
    assert_eq!(read(&view, cx), ("11".into(), 11.0, vec![11.0]));
    wheel(cx, -1.0);
    assert_eq!(read(&view, cx), ("10".into(), 10.0, vec![11.0, 10.0]));
}

#[gpui::test]
fn left_and_right_step_only_in_controller_mode(cx: &mut TestAppContext) {
    let (view, cx) = open_number(cx, 10.0);
    keys(cx, "tab left left");
    assert_eq!(
        read(&view, cx),
        ("10".into(), 10.0, vec![]),
        "left moves the caret"
    );
    type_text(cx, "3");
    assert_eq!(read(&view, cx).0, "310", "the caret moved to the start");
    keys(cx, "enter");
    assert_eq!(
        read(&view, cx),
        ("100".into(), 100.0, vec![100.0]),
        "310 is clamped"
    );

    cx.update(|_, cx| {
        let options = ThemeOptions {
            controller_mode: true,
            ..Default::default()
        };
        Theme::set_global(Theme::new(options), cx);
    });
    redraw(&view, cx);
    keys(cx, "left left");
    assert_eq!(
        read(&view, cx),
        ("98".into(), 98.0, vec![100.0, 99.0, 98.0])
    );
    keys(cx, "right");
    assert_eq!(
        read(&view, cx),
        ("99".into(), 99.0, vec![100.0, 99.0, 98.0, 99.0])
    );
}

#[gpui::test]
fn up_and_down_move_focus_in_controller_mode(cx: &mut TestAppContext) {
    let (view, cx) = open_number(cx, 10.0);
    cx.update(|_, cx| {
        let options = ThemeOptions {
            controller_mode: true,
            ..Default::default()
        };
        Theme::set_global(Theme::new(options), cx);
    });
    redraw(&view, cx);
    keys(cx, "tab right");
    assert_eq!(read(&view, cx), ("11".into(), 11.0, vec![11.0]));

    // Down leaves the field for the button below without changing the value.
    keys(cx, "down");
    assert_eq!(focused(&view, cx, |v| &v.focus).as_deref(), Some("save"));
    assert_eq!(read(&view, cx), ("11".into(), 11.0, vec![11.0]));
    keys(cx, "up");
    assert_eq!(focused(&view, cx, |v| &v.focus).as_deref(), Some("count"));
    keys(cx, "up");
    assert_eq!(read(&view, cx), ("11".into(), 11.0, vec![11.0]), "no step");
}

#[test]
fn spec_clamps() {
    let spec = NumberSpec::integer(-5.0, 5.0);
    assert_eq!(spec.clamp(9.0), 5.0);
    assert_eq!(spec.clamp(-9.0), -5.0);
    assert_eq!(spec.clamp(f64::NAN), -5.0);
    assert!(spec.is_valid());
    assert!(!NumberSpec { step: 0.0, ..spec }.is_valid());
    assert!(!NumberSpec { max: -6.0, ..spec }.is_valid());
}

#[test]
fn spec_steps_on_the_grid_without_drift() {
    let tenths = NumberSpec::integer(0.0, 1.0)
        .with_step(0.1)
        .with_decimals(1);
    assert_eq!(tenths.step(0.2, 1), 0.3);
    assert_eq!(tenths.step(0.3, -1), 0.2);
    let mut value = 0.0;
    for _ in 0..7 {
        value = tenths.step(value, 1);
    }
    assert_eq!(value, 0.7);
    assert_eq!(tenths.step(1.0, 1), 1.0, "clamped at max");

    let fives = NumberSpec::integer(1.0, 100.0).with_step(5.0);
    assert_eq!(fives.step(1.0, 1), 6.0, "the grid starts at min");
    assert_eq!(fives.step(7.0, 1), 11.0, "off-grid snaps up");
    assert_eq!(fives.step(7.0, -1), 6.0, "off-grid snaps down");

    // A typed off-grid value steps from its unrounded value, not the rounded display.
    let ints = NumberSpec::integer(0.0, 10.0);
    let up = ints.parse_unrounded("2.6").map(|v| ints.step(v, 1));
    let down = ints.parse_unrounded("2.4").map(|v| ints.step(v, -1));
    assert_eq!((up, down), (Some(3.0), Some(2.0)));
}

#[test]
fn spec_parses_numbers_only() {
    let spec = NumberSpec::integer(-100.0, 100.0)
        .with_step(0.5)
        .with_decimals(1);
    assert_eq!(spec.parse(" 42 "), Some(42.0));
    assert_eq!(spec.parse("-3"), Some(-3.0));
    assert_eq!(spec.parse(".5"), Some(0.5));
    assert_eq!(spec.parse("2."), Some(2.0));
    assert_eq!(spec.parse("1.26"), Some(1.3), "rounded to the decimals");
    assert_eq!(spec.parse_unrounded("1.26"), Some(1.26), "not rounded");
    assert_eq!(spec.parse_unrounded("999"), Some(100.0), "still clamped");
    assert_eq!(spec.parse_unrounded("1e3"), None);
    assert_eq!(spec.parse("999"), Some(100.0), "clamped");
    for garbage in [
        "", "-", ".", "1.2.3", "1e3", "inf", "NaN", "abc", "4x", "--1",
    ] {
        assert_eq!(spec.parse(garbage), None, "{garbage:?}");
    }
}

#[test]
fn spec_formats_with_its_decimals() {
    let spec = NumberSpec::integer(-10.0, 10.0).with_decimals(2);
    assert_eq!(spec.format(1.5), "1.50");
    assert_eq!(spec.format(-0.0), "0.00");
    assert_eq!(spec.format(-0.001), "0.00");
    assert_eq!(NumberSpec::integer(0.0, 10.0).format(3.0), "3");
}

#[test]
fn a_fine_step_raises_the_decimals_shown_and_parsed() {
    let halves = NumberSpec::integer(0.0, 10.0).with_step(0.5);
    assert_eq!(halves.effective_decimals(), 1);
    let half = halves.step(0.0, 1);
    assert_eq!(half, 0.5);
    assert_eq!(halves.format(half), "0.5", "not rounded to 0 decimals");
    assert_eq!(
        halves.parse(&halves.format(half)),
        Some(0.5),
        "blur keeps it"
    );
    // An off-grid min counts too; the display decimals still win when larger.
    assert_eq!(
        NumberSpec::integer(0.25, 10.0).effective_decimals(),
        2,
        "min 0.25"
    );
    // So does a finer max: stepping to 10.25 must not show (and commit) 10.3.
    let fine_max = NumberSpec::integer(0.0, 10.25);
    assert_eq!(fine_max.effective_decimals(), 2, "max 10.25");
    assert_eq!(fine_max.format(fine_max.step(10.0, 1)), "10.25");
    assert_eq!(halves.with_decimals(3).effective_decimals(), 3);
    assert_eq!(NumberSpec::integer(0.0, 10.0).effective_decimals(), 0);
}

#[test]
fn tiny_steps_keep_their_decimals_up_to_ten() {
    let tiny = NumberSpec::integer(0.0, 1.0).with_step(1e-7);
    assert_eq!(tiny.effective_decimals(), 7);
    assert_eq!(tiny.format(tiny.step(0.0, 1)), "0.0000001");
    let thirds = NumberSpec::integer(0.0, 1.0).with_step(1.0 / 3.0);
    assert_eq!(thirds.effective_decimals(), 10, "capped");
    assert_eq!(
        NumberSpec::integer(0.0, 1.0)
            .with_step(1e-12)
            .effective_decimals(),
        10,
        "capped"
    );
}
