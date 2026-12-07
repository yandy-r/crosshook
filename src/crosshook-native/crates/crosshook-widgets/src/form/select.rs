//! [`Select`]: pick one of a fixed list of options from a popup list.

mod list;
mod matching;
mod option;
mod overlay;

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
use option::report;
pub use option::SelectOption;

use crate::focus::{A11y, FocusId, FocusLayer, Focusable, Role, Zone};
use crate::overlay::Overlays;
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

/// A [`Select`]'s UI state: whether its list is open (in the window's overlays or inline), the
/// inline list's highlight and the type-ahead word. Create it once per select with
/// `cx.new(|_| SelectState::new())` and keep it.
#[derive(Default)]
pub struct SelectState {
    popup: Popup,
    /// The list open in the window's overlays.
    overlay: Option<overlay::Open>,
    /// The open overlay list's pick reporter, refreshed every frame with the select's props (its
    /// `on_change` can change while the list is open). The overlay host owns it.
    pick: std::rc::Weak<std::cell::RefCell<PickFn>>,
    /// Set by a press that starts while the overlay list is open, so the click it ends in (on the
    /// trigger) does not reopen the list the press closed.
    swallow_click: bool,
    type_ahead: TypeAhead,
}

impl SelectState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_open(&self) -> bool {
        self.popup.is_open() || self.overlay.is_some()
    }

    /// The highlighted option's index while the inline list is open. In the overlay list the
    /// highlight is the focused option, which the focus layer holds.
    pub fn highlighted(&self) -> Option<usize> {
        self.popup.highlighted()
    }
}

pub(super) type ChangeFn<V> = Rc<dyn Fn(&V, &mut Window, &mut App)>;

/// Reports the pick of an option index.
pub(super) type PickFn = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// A select: a focusable trigger showing the selected option's label that opens a list of
/// options.
///
/// Enter, Space, the gamepad's A or a click opens the list on the selected option. When the
/// window's root view attached [`Overlays`] (see [`Overlays::for_window`]) the list opens there,
/// as a list box in the overlay focus zone: it stacks above an open modal or popover, focus moves
/// to the selected option and returns to the trigger on close, Up, Down (the D-pad), Home and End
/// move between enabled options, letters jump by label, Enter, Space or A picks, Escape, B, Tab
/// or a press outside (the trigger included) closes without a change, and LB/RB stay inside the
/// list. Without overlays, or when the overlay stack is full or the list too long for it, the list
/// opens inline below the trigger, with the trigger keeping focus: Up and Down move the highlight
/// past disabled options, Home and End jump to the ends, Enter, Space or a click on an option
/// picks, and Escape, Tab or a click on the trigger closes without a change. Typing letters on a
/// closed select picks the option whose label starts with them at once (like a native select).
///
/// The overlay list closes when the select is disabled or its options or value change while it
/// is open, and right after the first frame that does not draw the select (a route change, a
/// collapsed section, a dropped [`SelectState`]); focus then returns as for any close. A list
/// under a dialog opened above it waits until that dialog closes. A pick reports
/// through the latest frame's `on_change`. Do not draw a select inside a cached view
/// (`AnyView::cached`), or in a virtual list's row inside a modal or popover: the overlays would
/// not see it drawn and would close its list.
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
    description: Option<SharedString>,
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
            description: None,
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

    /// An accessible description of the trigger (Classic's `aria-describedby` pointing at the
    /// field's help). Fixed text, never the value.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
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
        let overlays = Overlays::for_window(window, cx);
        overlay::sync(
            &state,
            overlays.as_ref(),
            &self.options,
            self.selected,
            self.disabled,
            window,
            cx,
        );
        // Tab, a click elsewhere or disabling the select closes the inline list.
        if state.read(cx).popup.is_open() && (self.disabled || !handle.contains_focused(window, cx))
        {
            state.update(cx, |s, _| s.popup.close());
        }
        let open = state.read(cx).is_open();
        let inline_open = state.read(cx).popup.is_open();
        // The options can shrink while the list is open: a stale highlight past the end is none.
        let highlighted = state
            .read(cx)
            .highlighted()
            .filter(|&i| i < self.options.len());
        let value = self.selected.map(|i| self.options[i].label.clone());
        let ctl = Rc::new(Control {
            state: state.clone(),
            label: self.label.clone(),
            options: self.options.clone(),
            selected: self.selected,
            on_change: self.on_change,
        });
        if let Some(slot) = state.read(cx).pick.upgrade() {
            *slot.borrow_mut() = ctl.reporter();
        }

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
            .child(state.read(cx).popup.probe())
            .capture_any_mouse_down(overlay::press_guard(&state));
        let (activate, click) = (ctl.clone(), ctl.clone());
        let (activate_in, click_in) = (overlays.clone(), overlays);
        let mut focusable = Focusable::new(
            self.id.clone(),
            self.zone,
            A11y::new(Role::ComboBox, self.label.to_string()),
            trigger,
        );
        if let Some(description) = self.description {
            focusable = focusable.description(description);
        }
        let focusable = focusable
            .disabled(self.disabled)
            .on_activate(move |window, cx| activate.activate(activate_in.as_ref(), window, cx))
            .on_click(move |_, cx| click.click(click_in.as_ref(), cx))
            .aria(move |el| {
                el.aria_expanded(open)
                    .when_some(value, StatefulInteractiveElement::aria_value)
            })
            .build(layer, window, cx);

        let list = inline_open.then(|| {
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
            .when(inline_open, |el| {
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
    label: SharedString,
    options: Rc<[SelectOption<V>]>,
    selected: Option<usize>,
    on_change: Option<ChangeFn<V>>,
}

impl<V: Clone + PartialEq + 'static> Control<V> {
    fn disabled(&self) -> Vec<bool> {
        self.options.iter().map(|o| o.disabled).collect()
    }

    /// Enter or Space: opens the list on the selected option, or picks the highlighted one in an
    /// open inline list.
    fn activate(self: &Rc<Self>, overlays: Option<&Overlays>, window: &mut Window, cx: &mut App) {
        overlay::forget_closed(&self.state, overlays, cx);
        if !self.state.read(cx).is_open() {
            self.open(overlays, cx);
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

    /// A click on the trigger: opens the list, or closes an open one without a change. The
    /// press already closed an open overlay list, so its click opens nothing.
    fn click(self: &Rc<Self>, overlays: Option<&Overlays>, cx: &mut App) {
        if self
            .state
            .update(cx, |s, _| std::mem::take(&mut s.swallow_click))
        {
            return;
        }
        overlay::forget_closed(&self.state, overlays, cx);
        if self.state.read(cx).is_open() {
            self.close(cx);
        } else {
            self.open(overlays, cx);
        }
    }

    /// Opens the list on the selected option, else the first enabled one: in `overlays` when
    /// they take it, else inline.
    fn open(self: &Rc<Self>, overlays: Option<&Overlays>, cx: &mut App) {
        let disabled = self.disabled();
        let start = self
            .selected
            .filter(|&i| !disabled[i])
            .or_else(|| moved(&disabled, None, Move::First));
        if let Some((open, pick)) =
            overlays.and_then(|overlays| overlay::open(overlays, self, start, cx))
        {
            self.state.update(cx, |s, cx| {
                s.overlay = Some(open);
                s.pick = pick;
                cx.notify();
            });
            return;
        }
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
        report(
            &self.options,
            self.selected,
            self.on_change.as_ref(),
            index,
            window,
            cx,
        );
    }

    /// [`Control::report`] as a closure that holds this frame's options, selection and
    /// `on_change`, never the select's state (the state stores it).
    fn reporter(&self) -> PickFn {
        let (options, selected, on_change) =
            (self.options.clone(), self.selected, self.on_change.clone());
        Rc::new(move |index, window, cx| {
            report(&options, selected, on_change.as_ref(), index, window, cx);
        })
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
