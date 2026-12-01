//! [`Select`]: pick one of a fixed list of options from a popup list.

mod list;
mod matching;

use std::rc::Rc;
use std::time::Instant;

use gpui::{
    actions, div, prelude::FluentBuilder as _, AnyElement, App, Entity, InteractiveElement as _,
    IntoElement as _, KeyBinding, KeyDownEvent, ParentElement as _, SharedString,
    StatefulInteractiveElement, Styled as _, Window,
};

pub(super) use list::{chevron, render as render_list, trigger_box, List, Popup, Row};
use matching::TypeAhead;
pub use matching::{filter_options, type_ahead_match};
pub(super) use matching::{moved, Move};

use crate::focus::{A11y, FocusId, FocusLayer, Focusable, Role, Zone};
use crate::theme::styles::{self, TextRole};
use crate::theme::ColorToken;

actions!(
    crosshook_select,
    [
        /// Down in an open list: highlight the next enabled option.
        SelectNext,
        /// Up in an open list: highlight the previous enabled option.
        SelectPrev,
        /// Home in an open list: highlight the first enabled option.
        SelectFirst,
        /// End in an open list: highlight the last enabled option.
        SelectLast,
        /// Escape in an open list: close it without a change.
        SelectClose,
    ]
);

/// Key context of a [`Select`] whose list is open. It sits below the focus layer's context, so
/// its arrows, Home and End win over focus moves only while the list is open.
const OPEN_CONTEXT: &str = "CrosshookSelectOpen";

/// Binds the open list's keys: Up, Down, Home, End and Escape.
pub(super) fn bind_keys(cx: &mut App) {
    let open = Some(OPEN_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("down", SelectNext, open),
        KeyBinding::new("up", SelectPrev, open),
        KeyBinding::new("home", SelectFirst, open),
        KeyBinding::new("end", SelectLast, open),
        KeyBinding::new("escape", SelectClose, open),
    ]);
}

/// One choice of a [`Select`] or [`crate::form::Combobox`].
#[derive(Debug, Clone, PartialEq)]
pub struct SelectOption<V> {
    pub value: V,
    pub label: SharedString,
    /// Drawn but never highlighted or picked.
    pub disabled: bool,
}

impl<V> SelectOption<V> {
    pub fn new(value: V, label: impl Into<SharedString>) -> Self {
        Self {
            value,
            label: label.into(),
            disabled: false,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

/// A [`Select`]'s UI state: whether its list is open, the highlighted option and the type-ahead
/// word. Create it once per select with `cx.new(|_| SelectState::new())` and keep it.
#[derive(Default)]
pub struct SelectState {
    popup: Popup,
    type_ahead: TypeAhead,
}

impl SelectState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_open(&self) -> bool {
        self.popup.is_open()
    }

    /// The highlighted option's index while the list is open.
    pub fn highlighted(&self) -> Option<usize> {
        self.popup.highlighted()
    }
}

pub(super) type ChangeFn<V> = Rc<dyn Fn(&V, &mut Window, &mut App)>;

/// A select: a focusable trigger showing the selected option's label that opens a list of
/// options.
///
/// Enter, Space or a click opens the list on the selected option. In the open list Up and Down
/// move the highlight past disabled options, Home and End jump to the ends, Enter, Space or a
/// click on an option picks, and Escape, Tab or a click on the trigger closes without a change. Typing letters jumps to the option
/// whose label starts with them: on a closed select that picks it at once (like a native
/// select), in an open list it moves the highlight.
///
/// The select holds no value: pass the current one each frame and apply
/// [`Select::on_change`]. Debug selectors: `select-trigger:<id>`, `select-list:<id>` and
/// `select-option:<id>:<index>`.
pub struct Select<V> {
    id: FocusId,
    state: Entity<SelectState>,
    options: Rc<[SelectOption<V>]>,
    selected: Option<usize>,
    label: SharedString,
    placeholder: SharedString,
    zone: Zone,
    disabled: bool,
    invalid: bool,
    on_change: Option<ChangeFn<V>>,
}

impl<V: Clone + PartialEq + 'static> Select<V> {
    /// A select over `options` showing `selected` (`None` shows the placeholder).
    pub fn new(
        id: impl Into<FocusId>,
        state: &Entity<SelectState>,
        options: Vec<SelectOption<V>>,
        selected: Option<&V>,
    ) -> Self {
        let id = id.into();
        let selected = selected.and_then(|value| options.iter().position(|o| &o.value == value));
        Self {
            label: id.as_str().to_owned().into(),
            id,
            state: state.clone(),
            options: options.into(),
            selected,
            placeholder: SharedString::default(),
            zone: Zone::Content,
            disabled: false,
            invalid: false,
            on_change: None,
        }
    }

    /// The accessible name (defaults to the id). Pair the select with a visible
    /// [`crate::form::Field`] label of the same text.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = label.into();
        self
    }

    /// Text shown while nothing is selected.
    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// The focus zone (default [`Zone::Content`]).
    pub fn zone(mut self, zone: Zone) -> Self {
        self.zone = zone;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Draws the danger border (a field error).
    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }

    /// Runs with the picked value when the user picks a different option.
    pub fn on_change(mut self, f: impl Fn(&V, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }

    /// Builds the element and registers the trigger with `layer` for this frame.
    pub fn build(self, layer: &mut FocusLayer, window: &mut Window, cx: &mut App) -> AnyElement {
        let theme = super::theme(cx);
        let handle = layer.handle(&self.id, cx);
        let state = self.state.clone();
        // Tab, a click elsewhere or disabling the select closes the list.
        if state.read(cx).is_open() && (self.disabled || !handle.contains_focused(window, cx)) {
            state.update(cx, |s, _| s.popup.close());
        }
        let open = state.read(cx).is_open();
        // The options can shrink while the list is open: a stale highlight past the end is none.
        let highlighted = state
            .read(cx)
            .highlighted()
            .filter(|&i| i < self.options.len());
        let value = self.selected.map(|i| self.options[i].label.clone());
        let ctl = Rc::new(Control {
            state: state.clone(),
            options: self.options.clone(),
            selected: self.selected,
            on_change: self.on_change,
        });

        let text = match &value {
            Some(label) => div().child(label.clone()),
            None => div()
                .text_color(theme.color(ColorToken::TextSubtle))
                .child(self.placeholder.clone()),
        };
        let selector = format!("select-trigger:{}", self.id);
        let trigger = styles::text(&theme, TextRole::Body)
            .apply(trigger_box(&theme, self.invalid, self.disabled))
            .debug_selector(move || selector)
            .child(text.flex_1())
            .child(chevron(&theme))
            .child(state.read(cx).popup.probe());
        let (activate, click) = (ctl.clone(), ctl.clone());
        let focusable = Focusable::new(
            self.id.clone(),
            self.zone,
            A11y::new(Role::ComboBox, self.label.to_string()),
            trigger,
        )
        .disabled(self.disabled)
        .on_activate(move |window, cx| activate.activate(window, cx))
        .on_click(move |_, cx| click.click(cx))
        .aria(move |el| {
            el.aria_expanded(open)
                .when_some(value, StatefulInteractiveElement::aria_value)
        })
        .build(layer, window, cx);

        let list = open.then(|| {
            let rows = self
                .options
                .iter()
                .enumerate()
                .map(|(index, option)| Row {
                    index,
                    label: option.label.clone(),
                    disabled: option.disabled,
                    selected: self.selected == Some(index),
                })
                .collect();
            let pick = ctl.clone();
            let dismiss = state.clone();
            let list = List {
                kind: "select",
                id: self.id.as_str().to_owned().into(),
                label: self.label.clone(),
                rows,
                highlighted,
                on_pick: Rc::new(move |index, window, cx| pick.commit(index, window, cx)),
                on_dismiss: Rc::new(move |position, _, cx| {
                    dismiss.update(cx, |s, cx| {
                        if !s.popup.on_trigger(position) {
                            s.popup.close();
                            cx.notify();
                        }
                    });
                }),
            };
            render_list(&state.read(cx).popup, list, window, cx)
        });

        let keys = ctl.clone();
        div()
            .flex()
            .flex_col()
            .when(!self.disabled, |el| {
                el.on_key_down(move |event, window, cx| keys.type_ahead(event, window, cx))
            })
            .when(open, |el| {
                let close = ctl.clone();
                el.key_context(OPEN_CONTEXT)
                    .on_action(stepper::<SelectNext, V>(&ctl, Move::Next))
                    .on_action(stepper::<SelectPrev, V>(&ctl, Move::Prev))
                    .on_action(stepper::<SelectFirst, V>(&ctl, Move::First))
                    .on_action(stepper::<SelectLast, V>(&ctl, Move::Last))
                    .on_action(move |_: &SelectClose, _, cx| close.close(cx))
            })
            .child(focusable)
            .children(list)
            .into_any_element()
    }
}

/// An action handler that moves the highlight by `mv`.
fn stepper<A: gpui::Action, V: Clone + PartialEq + 'static>(
    ctl: &Rc<Control<V>>,
    mv: Move,
) -> impl Fn(&A, &mut Window, &mut App) + 'static {
    let ctl = ctl.clone();
    move |_, _, cx| ctl.step(mv, cx)
}

/// What the select's key, click and action handlers share.
struct Control<V> {
    state: Entity<SelectState>,
    options: Rc<[SelectOption<V>]>,
    selected: Option<usize>,
    on_change: Option<ChangeFn<V>>,
}

impl<V: Clone + PartialEq + 'static> Control<V> {
    fn disabled(&self) -> Vec<bool> {
        self.options.iter().map(|o| o.disabled).collect()
    }

    /// Enter or Space: opens the list on the selected option, or picks the highlighted one in an
    /// open list.
    fn activate(&self, window: &mut Window, cx: &mut App) {
        if !self.state.read(cx).is_open() {
            self.open(cx);
        } else if let Some(index) = self.highlighted(cx) {
            self.commit(index, window, cx);
        } else {
            self.close(cx);
        }
    }

    /// The live highlight, limited to the options (they can shrink while the list is open).
    fn highlighted(&self, cx: &App) -> Option<usize> {
        self.state
            .read(cx)
            .highlighted()
            .filter(|&i| i < self.options.len())
    }

    /// A click on the trigger: opens the list, or closes an open one without a change.
    fn click(&self, cx: &mut App) {
        if self.state.read(cx).is_open() {
            self.close(cx);
        } else {
            self.open(cx);
        }
    }

    /// Opens the list on the selected option, else the first enabled one.
    fn open(&self, cx: &mut App) {
        let disabled = self.disabled();
        let start = self
            .selected
            .filter(|&i| !disabled[i])
            .or_else(|| moved(&disabled, None, Move::First));
        self.state.update(cx, |s, cx| {
            s.popup.open(start);
            cx.notify();
        });
    }

    fn step(&self, mv: Move, cx: &mut App) {
        let disabled = self.disabled();
        self.state.update(cx, |s, cx| {
            // `moved` treats a highlight past the end (the options shrank) as none.
            let from = s.popup.highlighted();
            s.popup.step(&disabled, from, mv);
            cx.notify();
        });
    }

    fn close(&self, cx: &mut App) {
        self.state.update(cx, |s, cx| {
            s.popup.close();
            cx.notify();
        });
    }

    /// Closes the list and reports `index` if it differs from the selected option.
    fn commit(&self, index: usize, window: &mut Window, cx: &mut App) {
        self.close(cx);
        self.report(index, window, cx);
    }

    fn report(&self, index: usize, window: &mut Window, cx: &mut App) {
        let Some(option) = self.options.get(index) else {
            return;
        };
        if option.disabled || self.selected == Some(index) {
            return;
        }
        if let Some(on_change) = &self.on_change {
            on_change(&option.value, window, cx);
        }
    }

    /// A printable key: extends the type-ahead word, then highlights (open) or picks (closed)
    /// the option it matches.
    fn type_ahead(&self, event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
        let modifiers = &event.keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform || modifiers.function {
            return;
        }
        let Some(text) = event.keystroke.key_char.as_deref() else {
            return;
        };
        if text.is_empty() || text.chars().any(char::is_control) {
            return;
        }
        let (open, pick) = self.state.update(cx, |s, cx| {
            let open = s.popup.is_open();
            let current = if open {
                s.popup.highlighted()
            } else {
                self.selected
            };
            let query = s.type_ahead.push(text, Instant::now());
            let found = type_ahead_match(&self.options, query, current);
            if open && found.is_some() {
                s.popup.highlight(found);
                cx.notify();
            }
            (open, found)
        });
        cx.stop_propagation();
        if let (false, Some(index)) = (open, pick) {
            self.report(index, window, cx);
        }
    }
}
