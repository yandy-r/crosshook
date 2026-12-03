//! [`OptionGroup`] and [`Checkbox`]: rows drawn from plain data, toggles
//! reported through the callback by keyboard, disabled rows inert, and the
//! info button carrying the tooltip text as its description.

use gpui::{div, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _, Window};

use super::{drawn, focused, keys, open};
use crate::focus::FocusLayer;
use crate::form::{Checkbox, OptionGroup, OptionPill, OptionRow};
use crate::theme::styles::Tone;

/// A screen with one group of three options (the middle one disabled) and a
/// plain check box after it.
struct View {
    focus: FocusLayer,
    enabled: Vec<String>,
    flag: bool,
    toggles: Vec<(String, bool)>,
}

fn row(id: &str, checked: bool, disabled: bool) -> OptionRow {
    OptionRow {
        id: id.to_owned().into(),
        label: id.to_uppercase().into(),
        description: format!("{id} description").into(),
        checked,
        disabled,
        pills: vec![OptionPill::new(format!("pill {id}"), Tone::Neutral)],
        info: Some(format!("About {id}").into()),
    }
}

impl Render for View {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let rows = ["a", "b", "c"]
            .into_iter()
            .map(|id| row(id, self.enabled.iter().any(|e| e == id), id == "b"))
            .collect();
        let this = cx.entity().downgrade();
        let group = OptionGroup::new("opt", "Input & Controller")
            .warning(Some("A conflicts with C."))
            .rows(rows)
            .on_toggle(move |id, next, _, cx| {
                let id = id.to_owned();
                this.update(cx, |view, cx| {
                    view.toggles.push((id.clone(), next));
                    if next {
                        view.enabled.push(id);
                    } else {
                        view.enabled.retain(|e| *e != id);
                    }
                    cx.notify();
                })
                .ok();
            })
            .build(&mut self.focus, window, cx);
        let this = cx.entity().downgrade();
        let flag = Checkbox::new("flag", "Fullscreen")
            .hint("-f")
            .checked(self.flag)
            .on_change(move |next, _, cx| {
                this.update(cx, |view, cx| {
                    view.flag = next;
                    cx.notify();
                })
                .ok();
            })
            .build(&mut self.focus, window, cx);
        let root = div().size_full().flex().flex_col().child(group).child(flag);
        self.focus.install(root, |v: &mut View| &mut v.focus, cx)
    }
}

fn open_view(cx: &mut gpui::TestAppContext) -> (Entity<View>, &mut gpui::VisualTestContext) {
    open(cx, |_, cx| View {
        focus: FocusLayer::new("t", cx),
        enabled: Vec::new(),
        flag: false,
        toggles: Vec::new(),
    })
}

#[gpui::test]
fn rows_draw_their_legend_warning_and_pills(cx: &mut gpui::TestAppContext) {
    let (_view, cx) = open_view(cx);
    assert!(drawn(cx, "legend:opt"));
    assert!(drawn(cx, "banner:A conflicts with C."));
    assert!(drawn(cx, "pill:pill a"));
    assert!(drawn(cx, "pill:pill c"));
    assert!(drawn(cx, "checkbox:opt.a"));
    assert!(!drawn(cx, "checkbox-checked:opt.a"));
}

#[gpui::test]
fn the_keyboard_toggles_a_row_and_skips_the_disabled_one(cx: &mut gpui::TestAppContext) {
    let (view, cx) = open_view(cx);
    keys(cx, "tab");
    assert_eq!(focused(&view, cx, |v| &v.focus).as_deref(), Some("opt.a"));
    keys(cx, "space");
    assert_eq!(
        view.read_with(cx, |v, _| v.toggles.clone()),
        [("a".to_owned(), true)]
    );
    assert!(drawn(cx, "checkbox-checked:opt.a"));
    keys(cx, "space");
    assert_eq!(
        view.read_with(cx, |v, _| v.toggles.last().cloned()),
        Some(("a".to_owned(), false))
    );
    // The info button, then the next enabled row: the disabled row is no stop.
    keys(cx, "tab");
    assert_eq!(
        focused(&view, cx, |v| &v.focus).as_deref(),
        Some("opt.a.info")
    );
    keys(cx, "tab tab");
    assert_eq!(focused(&view, cx, |v| &v.focus).as_deref(), Some("opt.c"));
}

#[gpui::test]
fn a_plain_checkbox_reports_its_next_state(cx: &mut gpui::TestAppContext) {
    let (view, cx) = open_view(cx);
    for _ in 0..8 {
        if focused(&view, cx, |v| &v.focus).as_deref() == Some("flag") {
            break;
        }
        keys(cx, "tab");
    }
    assert_eq!(focused(&view, cx, |v| &v.focus).as_deref(), Some("flag"));
    keys(cx, "enter");
    assert!(view.read_with(cx, |v, _| v.flag));
    assert!(drawn(cx, "checkbox-checked:flag"));
}

/// Two groups sharing one focus prefix, with a pill text repeated on every
/// row: the keys keep the groups apart and each row scopes its pills.
struct Twins {
    focus: FocusLayer,
}

impl Render for Twins {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let shared = |id: &str| OptionRow {
            pills: vec![OptionPill::new("Recommended", Tone::Accent)],
            ..row(id, false, false)
        };
        let first = OptionGroup::new("args", "Graphics")
            .key("args.graphics")
            .rows(vec![shared("a"), shared("b")])
            .build(&mut self.focus, window, cx);
        let second = OptionGroup::new("args", "Compatibility")
            .key("args.compat")
            .rows(vec![shared("c")])
            .build(&mut self.focus, window, cx);
        let root = div().flex().flex_col().child(first).child(second);
        self.focus.install(root, |v: &mut Twins| &mut v.focus, cx)
    }
}

#[gpui::test]
fn groups_sharing_a_prefix_are_keyed_apart(cx: &mut gpui::TestAppContext) {
    let (view, cx) = open(cx, |_, cx| Twins {
        focus: FocusLayer::new("t", cx),
    });
    assert!(drawn(cx, "legend:args.graphics"));
    assert!(drawn(cx, "legend:args.compat"));
    assert!(drawn(cx, "pill:Recommended"));
    keys(cx, "tab tab tab");
    assert_eq!(focused(&view, cx, |v| &v.focus).as_deref(), Some("args.b"));
}
