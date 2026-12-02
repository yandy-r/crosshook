//! [`Suggestions`] on a [`TextInput`], through GPUI Kit's own `<input list>` popup: real
//! keystrokes and clicks in a headless window.

use gpui::{
    div, px, AppContext as _, Context, Entity, IntoElement, Modifiers, ParentElement as _, Render,
    Styled as _, TestAppContext, VisualTestContext, Window,
};

use super::{drawn, focused, keys, open, type_text};
use crate::focus::FocusLayer;
use crate::form::{Suggestions, TextInput, TextInputState};

const TITLES: [&str; 5] = [
    "Elden Ring",
    "Elden Ring Nightreign",
    "The Elden",
    "elden",
    "Other",
];

/// Debug selectors of the five options' rows.
const ROW: [&str; 5] = [
    "text-input-suggestion:title:0",
    "text-input-suggestion:title:1",
    "text-input-suggestion:title:2",
    "text-input-suggestion:title:3",
    "text-input-suggestion:title:4",
];

const NONE: [usize; 5] = [0, 1, 2, 3, 4];

struct View {
    focus: FocusLayer,
    input: Entity<TextInputState>,
    /// Attached to the field while set (the builder is what attaches them).
    suggestions: Option<Suggestions>,
    value: String,
    submits: usize,
    disabled: bool,
}

impl Render for View {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let (a, b) = (cx.weak_entity(), cx.weak_entity());
        let input = TextInput::new("title", &self.input, self.value.clone())
            .label("Title")
            .disabled(self.disabled);
        let input = match self.suggestions.as_ref() {
            Some(suggestions) => input.suggestions(suggestions),
            None => input,
        };
        let field = input
            .on_change(move |value, _, cx| {
                a.update(cx, |v, cx| {
                    v.value = value;
                    cx.notify();
                })
                .ok();
            })
            .on_submit(move |_, cx| {
                b.update(cx, |v, _| v.submits += 1).ok();
            })
            .build(&mut self.focus, window, cx);
        let root = div()
            .size_full()
            .p(px(20.))
            .child(div().w(px(240.)).child(field));
        self.focus.install(root, |v: &mut View| &mut v.focus, cx)
    }
}

/// A window with the field focused, offering `options` (`None` attaches no suggestions).
fn mount<'cx>(
    cx: &'cx mut TestAppContext,
    options: Option<&[&str]>,
) -> (Entity<View>, &'cx mut VisualTestContext) {
    let (view, cx) = open(cx, |window, cx| {
        let suggestions = options.map(|options| {
            let suggestions = Suggestions::new(window, cx);
            suggestions.set(options.iter().copied(), cx);
            suggestions
        });
        View {
            focus: FocusLayer::new("t", cx),
            input: cx.new(|cx| TextInputState::new(window, cx)),
            suggestions,
            value: String::new(),
            submits: 0,
            disabled: false,
        }
    });
    // gpui reports focus and blur only for the active window.
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    // The field is the first Tab stop.
    keys(cx, "tab");
    assert_eq!(focused(&view, cx, |v| &v.focus).as_deref(), Some("title"));
    (view, cx)
}

/// Replaces the options, as a screen does when a lookup finishes.
fn suggest(view: &Entity<View>, cx: &mut VisualTestContext, options: &[&str]) {
    view.update(cx, |v, cx| {
        v.suggestions
            .as_ref()
            .expect("suggestions attached")
            .set(options.iter().copied(), cx);
    });
    cx.run_until_parked();
}

/// The field's text, as the Kit input holds it.
fn text(view: &Entity<View>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |v, cx| {
        v.input.read(cx).input.read(cx).value().to_string()
    })
}

/// The last value the field reported through `on_change` (what a form would hold).
fn form_value(view: &Entity<View>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |v, _| v.value.clone())
}

fn submits(view: &Entity<View>, cx: &mut VisualTestContext) -> usize {
    view.read_with(cx, |v, _| v.submits)
}

fn options_len(view: &Entity<View>, cx: &mut VisualTestContext) -> usize {
    view.read_with(cx, |v, cx| v.suggestions.as_ref().unwrap().len(cx))
}

/// Asserts which option rows the last frame drew.
fn rows(cx: &mut VisualTestContext, shown: &[usize], hidden: &[usize]) {
    for shown in shown {
        assert!(drawn(cx, ROW[*shown]), "row {shown} drawn");
    }
    for hidden in hidden {
        assert!(!drawn(cx, ROW[*hidden]), "row {hidden} hidden");
    }
}

#[gpui::test]
fn typing_offers_matching_rows_and_the_keyboard_accepts_one(cx: &mut TestAppContext) {
    let (view, cx) = mount(cx, Some(&TITLES));
    // Nothing shows until the user types.
    rows(cx, &[], &NONE);

    type_text(cx, "el");
    assert_eq!(text(&view, cx), "el");
    // Every option containing "el", case-insensitively, in the order given.
    rows(cx, &[0, 1, 2, 3], &[4]);

    // Nothing is highlighted until Down, so Enter submits the typed text.
    keys(cx, "enter");
    assert_eq!(submits(&view, cx), 1);
    assert_eq!(form_value(&view, cx), "el");
    rows(cx, &[], &NONE);

    // Down opens the rows with the first one highlighted; Up above it returns to the typed
    // text, which Enter then submits.
    keys(cx, "down up enter");
    assert_eq!(submits(&view, cx), 2);
    assert_eq!(form_value(&view, cx), "el");
    rows(cx, &[], &NONE);

    // Down, Down, Enter: the second row's text replaces the field's, reported like typing, and
    // accepting a row is not submitting.
    keys(cx, "down down enter");
    assert_eq!(text(&view, cx), "Elden Ring Nightreign");
    assert_eq!(form_value(&view, cx), "Elden Ring Nightreign");
    assert_eq!(submits(&view, cx), 2);
    rows(cx, &[], &NONE);
    assert_eq!(focused(&view, cx, |v| &v.focus).as_deref(), Some("title"));

    // The rows are closed, so the next Enter submits.
    keys(cx, "enter");
    assert_eq!(submits(&view, cx), 3);

    // The exact typed text is not offered: Down has nothing to open, and Enter submits.
    keys(cx, "down");
    rows(cx, &[], &NONE);
    keys(cx, "enter");
    assert_eq!(submits(&view, cx), 4);
    assert_eq!(text(&view, cx), "Elden Ring Nightreign");
}

#[gpui::test]
fn enter_on_text_nothing_matches_submits_it(cx: &mut TestAppContext) {
    let (view, cx) = mount(cx, Some(&TITLES));
    type_text(cx, "hollow");
    rows(cx, &[], &NONE);
    // Down has nothing to offer, so it stays the input's, and Enter submits the typed text.
    keys(cx, "down enter");
    assert_eq!(submits(&view, cx), 1);
    assert_eq!(form_value(&view, cx), "hollow");
    assert_eq!(text(&view, cx), "hollow");
}

#[gpui::test]
fn escape_closes_the_rows_without_a_change(cx: &mut TestAppContext) {
    let (view, cx) = mount(cx, Some(&TITLES));
    type_text(cx, "el");
    rows(cx, &[0, 1, 2, 3], &[4]);
    keys(cx, "down escape");
    rows(cx, &[], &NONE);
    assert_eq!(text(&view, cx), "el");
    assert_eq!(submits(&view, cx), 0);
    // The typed text stays, and Enter submits it.
    keys(cx, "enter");
    assert_eq!(submits(&view, cx), 1);
}

#[gpui::test]
fn clicking_a_row_puts_its_text_in_the_field_and_keeps_focus(cx: &mut TestAppContext) {
    let (view, cx) = mount(cx, Some(&TITLES));
    type_text(cx, "el");
    let row = cx.debug_bounds(ROW[3]).expect("row drawn");
    cx.simulate_click(row.center(), Modifiers::default());
    cx.run_until_parked();
    assert_eq!(text(&view, cx), "elden");
    assert_eq!(form_value(&view, cx), "elden");
    assert_eq!(submits(&view, cx), 0);
    assert_eq!(focused(&view, cx, |v| &v.focus).as_deref(), Some("title"));
    rows(cx, &[], &NONE);
}

#[gpui::test]
fn options_can_arrive_or_change_while_the_field_is_in_use(cx: &mut TestAppContext) {
    let (view, cx) = mount(cx, Some(&[]));
    assert_eq!(options_len(&view, cx), 0);
    type_text(cx, "el");
    rows(cx, &[], &NONE);

    // Options that arrive for the text already typed show without typing again.
    suggest(&view, cx, &["Elden Ring", "Other"]);
    assert_eq!(options_len(&view, cx), 2);
    rows(cx, &[0], &[1, 2, 3, 4]);
    // Setting the same options again changes nothing.
    suggest(&view, cx, &["Elden Ring", "Other"]);
    rows(cx, &[0], &[1, 2, 3, 4]);

    // New options filter the typed text again, in their new order.
    suggest(&view, cx, &["Elden Ring Nightreign", "Hollow Knight"]);
    rows(cx, &[0], &[1, 2, 3, 4]);
    keys(cx, "down enter");
    assert_eq!(text(&view, cx), "Elden Ring Nightreign");
    assert_eq!(form_value(&view, cx), "Elden Ring Nightreign");
    assert_eq!(submits(&view, cx), 0);

    // Emptied: nothing is offered any more, so Down stays the input's and Enter submits.
    suggest(&view, cx, &[]);
    assert_eq!(options_len(&view, cx), 0);
    rows(cx, &[], &NONE);
    keys(cx, "down enter");
    assert_eq!(submits(&view, cx), 1);
    assert_eq!(text(&view, cx), "Elden Ring Nightreign");
}

#[gpui::test]
fn a_disabled_field_offers_nothing(cx: &mut TestAppContext) {
    let (view, cx) = mount(cx, Some(&TITLES));
    type_text(cx, "el");
    rows(cx, &[0, 1, 2, 3], &[4]);
    view.update(cx, |v, cx| {
        v.disabled = true;
        cx.notify();
    });
    cx.run_until_parked();
    rows(cx, &[], &NONE);
}

#[gpui::test]
fn a_field_without_suggestions_offers_nothing(cx: &mut TestAppContext) {
    let (view, cx) = mount(cx, None);
    type_text(cx, "el");
    assert_eq!(text(&view, cx), "el");
    rows(cx, &[], &NONE);
    keys(cx, "down enter");
    assert_eq!(submits(&view, cx), 1);
    assert_eq!(form_value(&view, cx), "el");
}
