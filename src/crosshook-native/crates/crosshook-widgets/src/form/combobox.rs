//! [`Combobox`]: a text field that filters a list of options as the user types.

use std::rc::Rc;

use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, AppContext as _, Context, Entity,
    Focusable as _, InteractiveElement as _, IntoElement as _, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window,
};
use gpui_component::input::{Enter, Escape, Input, InputEvent, InputState, MoveDown, MoveUp};

use super::select::{
    chevron, filter_options, render_list, trigger_box, ChangeFn, List, Move, Popup, Row,
    SelectOption,
};
use crate::focus::{A11y, FocusId, FocusLayer, Focusable, Role, Zone};
use crate::ime::guard_composition;

/// A [`Combobox`]'s UI state: the GPUI Kit text field, whether the list is open and its
/// highlight. Create it once per combobox with `cx.new(|cx| ComboboxState::new(window, cx))` and
/// keep it.
pub struct ComboboxState {
    pub(in crate::form) input: Entity<InputState>,
    popup: Popup,
    /// Whether the field holds a query the user typed (the list is filtered by it) rather than
    /// the selected option's label.
    typed: bool,
    /// The selected option's label as of the last frame, restored on Escape and blur.
    selected_label: SharedString,
    /// Whether the field had focus in the last frame.
    focused: bool,
    placeholder: SharedString,
    _input_events: Subscription,
}

impl ComboboxState {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx));
        let input_events = cx.subscribe_in(&input, window, Self::on_input);
        Self {
            input,
            popup: Popup::default(),
            typed: false,
            selected_label: SharedString::default(),
            focused: false,
            placeholder: SharedString::default(),
            _input_events: input_events,
        }
    }

    /// The text field.
    pub fn input(&self) -> &Entity<InputState> {
        &self.input
    }

    pub fn is_open(&self) -> bool {
        self.popup.is_open()
    }

    /// The field's text: the query while the user types, else the selected option's label.
    pub fn text(&self, cx: &App) -> SharedString {
        self.input.read(cx).value()
    }

    fn on_input(
        &mut self,
        _: &Entity<InputState>,
        event: &InputEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let InputEvent::Change = event {
            self.typed = true;
            // The first match is highlighted once the list is drawn.
            self.popup.open(None);
            cx.notify();
        }
    }

    /// Closes the list and puts the selected option's label back in the field.
    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.popup.close();
        self.typed = false;
        self.set_text(self.selected_label.clone(), window, cx);
        cx.notify();
    }

    fn set_text(&self, text: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.input
            .update(cx, |input, cx| input.set_value(text, window, cx));
    }
}

/// A combobox: a text field whose typing filters a list of options (prefix matches first, then
/// other substring matches; see [`filter_options`]).
///
/// Focusing the field selects its text, so typing replaces the label with a query. Typing opens
/// the list with the first match highlighted. Down opens the full list on the
/// selected option, Up and Down move the highlight, Enter picks it and puts its label in the
/// field, and Escape (or leaving the field) closes the list and restores the selected label.
/// The field shows the selected label, following outside changes, except while it holds a typed
/// query.
///
/// Same builder as [`crate::form::Select`]. Debug selectors: `combobox-list:<id>` and
/// `combobox-option:<id>:<index>`.
pub struct Combobox<V> {
    id: FocusId,
    state: Entity<ComboboxState>,
    options: Rc<[SelectOption<V>]>,
    selected: Option<usize>,
    label: SharedString,
    placeholder: SharedString,
    zone: Zone,
    disabled: bool,
    invalid: bool,
    on_change: Option<ChangeFn<V>>,
}

impl<V: Clone + PartialEq + 'static> Combobox<V> {
    /// A combobox over `options` showing `selected` (`None` leaves the field empty).
    pub fn new(
        id: impl Into<FocusId>,
        state: &Entity<ComboboxState>,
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

    /// The accessible name (defaults to the id).
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = label.into();
        self
    }

    /// Text shown while the field is empty.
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

    /// Builds the element and registers the field with `layer` for this frame.
    pub fn build(self, layer: &mut FocusLayer, window: &mut Window, cx: &mut App) -> AnyElement {
        let theme = super::theme(cx);
        let state = self.state.clone();
        let input = state.read(cx).input.clone();
        let handle = input.read(cx).focus_handle(cx);
        let focused = !self.disabled && handle.contains_focused(window, cx);
        let selected_label = self
            .selected
            .map(|i| self.options[i].label.clone())
            .unwrap_or_default();
        self.sync(focused, &selected_label, window, cx);

        let ctl = Rc::new(Control {
            state: state.clone(),
            options: self.options.clone(),
            selected: self.selected,
            on_change: self.on_change,
        });
        let open = state.read(cx).popup.is_open();
        let listing = ctl.listing(cx);

        let field = trigger_box(&theme, self.invalid, self.disabled)
            .child(
                div()
                    .flex_1()
                    .child(Input::new(&input).appearance(false).disabled(self.disabled)),
            )
            .child(
                div()
                    .id(gpui::ElementId::Name(
                        format!("combobox-chevron:{}", self.id).into(),
                    ))
                    .debug_selector(|| format!("combobox-chevron:{}", self.id))
                    .when(!self.disabled, |el| {
                        let toggle = ctl.clone();
                        el.cursor_pointer()
                            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .on_click(move |_, window, cx| toggle.toggle(window, cx))
                    })
                    .child(chevron(&theme)),
            )
            .child(state.read(cx).popup.probe());
        let focusable = Focusable::new(
            self.id.clone(),
            self.zone,
            A11y::new(Role::ComboBox, self.label.to_string()),
            field,
        )
        .handle(handle)
        .disabled(self.disabled)
        .aria(move |el| el.aria_expanded(open).aria_value(selected_label))
        .build(layer, window, cx);

        let list = (open && !listing.matches.is_empty()).then(|| {
            let rows = listing
                .matches
                .iter()
                .map(|&index| Row {
                    index,
                    label: self.options[index].label.clone(),
                    disabled: self.options[index].disabled,
                    selected: self.selected == Some(index),
                })
                .collect();
            let pick = ctl.clone();
            let dismiss = state.clone();
            let list = List {
                kind: "combobox",
                id: self.id.as_str().to_owned().into(),
                label: self.label.clone(),
                rows,
                highlighted: listing.highlighted,
                on_pick: Rc::new(move |index, window, cx| pick.commit(index, window, cx)),
                on_dismiss: Rc::new(move |position, window, cx| {
                    dismiss.update(cx, |s, cx| {
                        if !s.popup.on_trigger(position) {
                            s.dismiss(window, cx);
                        }
                    });
                }),
            };
            render_list(&state.read(cx).popup, list, window, cx)
        });

        let (down, up, enter, escape) = (ctl.clone(), ctl.clone(), ctl.clone(), ctl);
        // The composition guard comes first: Enter and Escape belong to an IME composition
        // before they pick an option or close the list.
        guard_composition(div().flex().flex_col(), &input)
            .capture_action(move |_: &MoveDown, window, cx| down.down(window, cx))
            .capture_action(move |_: &MoveUp, _, cx| up.up(cx))
            .capture_action(move |_: &Enter, window, cx| enter.enter(window, cx))
            .capture_action(move |_: &Escape, window, cx| escape.escape(window, cx))
            .child(focusable)
            .children(list)
            .into_any_element()
    }

    /// Records the selected label and placeholder, selects the field's text when it gains focus,
    /// follows an outside selection change while focused unless the field holds a typed query,
    /// and while it is unfocused (Tab, a click elsewhere, disabled) closes the list and shows the
    /// selected label. Focus changes always redraw, so this also covers blur.
    fn sync(
        &self,
        focused: bool,
        selected_label: &SharedString,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.state.update(cx, |s, cx| {
            let outside_change = s.selected_label != *selected_label;
            s.selected_label = selected_label.clone();
            if s.placeholder != self.placeholder {
                s.placeholder = self.placeholder.clone();
                let placeholder = s.placeholder.clone();
                s.input.update(cx, |input, cx| {
                    input.set_placeholder(placeholder, window, cx);
                });
            }
            if focused {
                // The selection changed from outside while the field shows the selected label
                // (not a typed query): show the new one.
                if outside_change && !s.typed && s.input.read(cx).value() != *selected_label {
                    s.set_text(selected_label.clone(), window, cx);
                }
                if !s.focused {
                    // Selected so the first keystroke replaces the label with a query.
                    s.input.update(cx, |input, cx| input.select_all(window, cx));
                }
                s.focused = true;
                return;
            }
            s.focused = false;
            s.popup.close();
            s.typed = false;
            if s.input.read(cx).value() != *selected_label {
                s.set_text(selected_label.clone(), window, cx);
            }
        });
    }
}

/// What the combobox's key and click handlers share. The listed options and the highlight are
/// resolved from the live state when a handler runs (see [`Control::listing`]), never from the
/// frame the handler was built in.
struct Control<V> {
    state: Entity<ComboboxState>,
    options: Rc<[SelectOption<V>]>,
    selected: Option<usize>,
    on_change: Option<ChangeFn<V>>,
}

/// The listed options and the highlight, as of now.
struct Listing {
    /// The listed options' indices, in list order.
    matches: Vec<usize>,
    /// Whether each listed option is disabled.
    disabled: Vec<bool>,
    /// The highlighted row (a position in `matches`): the live highlight, else the first
    /// enabled row.
    highlighted: Option<usize>,
}

impl<V: Clone + PartialEq + 'static> Control<V> {
    /// The listed options (filtered by the field's text while the user types) and the
    /// highlight, limited to them.
    fn listing(&self, cx: &App) -> Listing {
        let state = self.state.read(cx);
        let matches: Vec<usize> = if state.typed {
            filter_options(&self.options, &state.input.read(cx).value())
        } else {
            (0..self.options.len()).collect()
        };
        let disabled: Vec<bool> = matches.iter().map(|&i| self.options[i].disabled).collect();
        let highlighted = state
            .popup
            .highlighted()
            .filter(|&row| row < matches.len())
            .or_else(|| super::select::moved(&disabled, None, Move::First));
        Listing {
            matches,
            disabled,
            highlighted,
        }
    }

    /// Down: opens the full list on the selected option, or moves the highlight down.
    fn down(&self, _: &mut Window, cx: &mut App) {
        if self.state.read(cx).is_open() {
            let listing = self.listing(cx);
            let row = super::select::moved(&listing.disabled, listing.highlighted, Move::Next);
            self.state.update(cx, |s, cx| {
                s.popup.open(row);
                cx.notify();
            });
        } else {
            self.open(cx);
        }
        cx.stop_propagation();
    }

    /// Opens the list on the selected option. Closed means the field shows the selected label,
    /// so the list is unfiltered.
    fn open(&self, cx: &mut App) {
        let row = self
            .selected
            .filter(|&i| !self.options[i].disabled)
            .or_else(|| self.listing(cx).highlighted);
        self.state.update(cx, |s, cx| {
            s.popup.open(row);
            cx.notify();
        });
    }

    /// A click on the chevron: focuses the field and opens the list, or closes an open one
    /// without a change.
    fn toggle(&self, window: &mut Window, cx: &mut App) {
        if self.state.read(cx).is_open() {
            self.state.update(cx, |s, cx| s.dismiss(window, cx));
            return;
        }
        let input = self.state.read(cx).input.clone();
        input.update(cx, |input, cx| input.focus(window, cx));
        self.open(cx);
    }

    /// Up: moves the highlight up in an open list; the field keeps Up otherwise.
    fn up(&self, cx: &mut App) {
        if !self.state.read(cx).is_open() {
            return;
        }
        let listing = self.listing(cx);
        self.state.update(cx, |s, cx| {
            s.popup
                .step(&listing.disabled, listing.highlighted, Move::Prev);
            cx.notify();
        });
        cx.stop_propagation();
    }

    /// Enter: picks the highlighted option in an open list.
    fn enter(&self, window: &mut Window, cx: &mut App) {
        if !self.state.read(cx).is_open() {
            return;
        }
        let listing = self.listing(cx);
        match listing.highlighted {
            Some(row) => self.commit(listing.matches[row], window, cx),
            None => self.state.update(cx, |s, cx| s.dismiss(window, cx)),
        }
        cx.stop_propagation();
    }

    /// Escape: closes the list and restores the selected label; the field keeps Escape when
    /// there is nothing to undo.
    fn escape(&self, window: &mut Window, cx: &mut App) {
        let state = self.state.read(cx);
        if !state.is_open() && !state.typed {
            return;
        }
        self.state.update(cx, |s, cx| s.dismiss(window, cx));
        cx.stop_propagation();
    }

    /// Puts option `index`'s label in the field, closes the list and reports the option if it
    /// differs from the selected one.
    fn commit(&self, index: usize, window: &mut Window, cx: &mut App) {
        let option = &self.options[index];
        if option.disabled {
            return;
        }
        self.state.update(cx, |s, cx| {
            s.popup.close();
            s.typed = false;
            s.set_text(option.label.clone(), window, cx);
            cx.notify();
        });
        if self.selected != Some(index) {
            if let Some(on_change) = &self.on_change {
                on_change(&option.value, window, cx);
            }
        }
    }
}
