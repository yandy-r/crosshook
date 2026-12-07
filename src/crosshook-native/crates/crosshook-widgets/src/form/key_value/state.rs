//! [`KeyValueTableState`]: the GPUI Kit inputs behind a [`super::KeyValueTable`].

use std::rc::Rc;

use gpui::{App, AppContext as _, Context, Entity, SharedString, Subscription, Window};
use gpui_component::input::{InputEvent, InputState};

use super::model::{KeyValueBlur, KeyValueCell, KeyValueRow};
use crate::form::show_text;

/// The table's change callback: the full new row list.
pub(super) type ChangeFn = Rc<dyn Fn(Vec<KeyValueRow>, &mut Window, &mut App)>;

/// The table's blur callback (see [`super::KeyValueTable::on_blur`]).
pub(super) type BlurFn = Rc<dyn Fn(KeyValueBlur, &mut Window, &mut App)>;

/// The control to focus once the next frame has drawn it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PendingFocus {
    Key(usize),
    Remove(usize),
    Add,
}

/// The two Kit inputs of one row.
struct RowInputs {
    key: Entity<InputState>,
    value: Entity<InputState>,
    _subscriptions: [Subscription; 2],
}

/// Ephemeral UI state of a [`super::KeyValueTable`]: one GPUI Kit input pair per row. The rows
/// themselves stay in the screen's form; a screen creates this once with
/// `cx.new(|cx| KeyValueTableState::new(window, cx))` and keeps it.
pub struct KeyValueTableState {
    inputs: Vec<RowInputs>,
    /// The rows of the last frame, with the edits reported since.
    rows: Vec<KeyValueRow>,
    /// The placeholders the inputs show (name, value).
    placeholders: [SharedString; 2],
    /// This frame's accessible description of every cell, spoken when one takes focus.
    pub(super) description: Option<SharedString>,
    on_change: Option<ChangeFn>,
    on_blur: Option<BlurFn>,
    pending_focus: Option<PendingFocus>,
}

impl KeyValueTableState {
    pub fn new(_: &mut Window, _: &mut Context<Self>) -> Self {
        Self {
            inputs: Vec::new(),
            rows: Vec::new(),
            placeholders: Default::default(),
            description: None,
            on_change: None,
            on_blur: None,
            pending_focus: None,
        }
    }

    /// Takes this frame's rows, placeholders and callbacks, and makes the inputs match the rows:
    /// adds or drops input pairs when the count changed, and sets the text of every input that
    /// differs from its cell. A focused input (the user is typing in it) keeps its text unless the
    /// cell changed from outside, i.e. differs from the last known rows (see
    /// [`crate::form::show_text`]).
    pub(super) fn sync(
        &mut self,
        rows: &[KeyValueRow],
        placeholders: [SharedString; 2],
        on_change: Option<ChangeFn>,
        on_blur: Option<BlurFn>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.on_change = on_change;
        self.on_blur = on_blur;
        if self.placeholders != placeholders {
            self.placeholders = placeholders;
            for inputs in &self.inputs {
                self.set_placeholders(inputs, window, cx);
            }
        }
        self.inputs.truncate(rows.len());
        while self.inputs.len() < rows.len() {
            let inputs = self.new_inputs(window, cx);
            self.inputs.push(inputs);
        }
        for (index, (inputs, row)) in self.inputs.iter().zip(rows).enumerate() {
            let known = self.rows.get(index);
            let (key, value) = (
                known.map(|k| k.key.as_str()),
                known.map(|k| k.value.as_str()),
            );
            show_text(&inputs.key, &row.key, key, window, cx);
            show_text(&inputs.value, &row.value, value, window, cx);
        }
        self.rows = rows.to_vec();
    }

    /// The key and value inputs of row `index`.
    pub(super) fn inputs(&self, index: usize) -> (&Entity<InputState>, &Entity<InputState>) {
        let inputs = &self.inputs[index];
        (&inputs.key, &inputs.value)
    }

    /// The focus requested by the last add or remove, once.
    pub(super) fn take_pending_focus(&mut self) -> Option<PendingFocus> {
        self.pending_focus.take()
    }

    /// Appends an empty row and asks for its key input to be focused. Returns the new rows and
    /// the callback to report them to.
    pub(super) fn add_row(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Vec<KeyValueRow>, Option<ChangeFn>) {
        let inputs = self.new_inputs(window, cx);
        self.inputs.push(inputs);
        self.rows.push(KeyValueRow::default());
        self.pending_focus = Some(PendingFocus::Key(self.rows.len() - 1));
        (self.rows.clone(), self.on_change.clone())
    }

    /// Removes row `index` and asks for focus on its neighbour: the remove button that takes its
    /// place, else the one above, else the add button.
    pub(super) fn remove_row(&mut self, index: usize) -> (Vec<KeyValueRow>, Option<ChangeFn>) {
        if index < self.rows.len() {
            self.rows.remove(index);
            if index < self.inputs.len() {
                self.inputs.remove(index);
            }
        }
        let left = self.rows.len();
        self.pending_focus = Some(match left {
            0 => PendingFocus::Add,
            _ => PendingFocus::Remove(index.min(left - 1)),
        });
        (self.rows.clone(), self.on_change.clone())
    }

    fn new_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) -> RowInputs {
        let key = cx.new(|cx| InputState::new(window, cx));
        let value = cx.new(|cx| InputState::new(window, cx));
        let subscriptions = [
            cx.subscribe_in(&key, window, Self::on_input),
            cx.subscribe_in(&value, window, Self::on_input),
        ];
        let inputs = RowInputs {
            key,
            value,
            _subscriptions: subscriptions,
        };
        self.set_placeholders(&inputs, window, cx);
        inputs
    }

    fn set_placeholders(&self, inputs: &RowInputs, window: &mut Window, cx: &mut App) {
        let [key, value] = self.placeholders.clone();
        inputs
            .key
            .update(cx, |input, cx| input.set_placeholder(key, window, cx));
        inputs
            .value
            .update(cx, |input, cx| input.set_placeholder(value, window, cx));
    }

    /// Reports an edit of one cell as the full new row list, and a cell losing focus.
    fn on_input(
        &mut self,
        input: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {}
            InputEvent::Blur => {
                self.blurred(input, window, cx);
                return;
            }
            InputEvent::Focus => {
                crate::a11y::description::announce_focused(self.description.as_ref(), cx);
                return;
            }
            _ => return,
        }
        let Some((index, column)) = self.locate(input) else {
            return;
        };
        let Some(row) = self.rows.get_mut(index) else {
            return;
        };
        let text = input.read(cx).value().to_string();
        match column {
            KeyValueCell::Key => row.key = text,
            KeyValueCell::Value => row.value = text,
        }
        if let Some(on_change) = self.on_change.clone() {
            // After this update, so the callback may read or update this state.
            let rows = self.rows.clone();
            window.defer(cx, move |window, cx| on_change(rows, window, cx));
        }
    }

    /// Reports that `input` lost focus with the rows as they stand, its edit applied. The change
    /// it may have reported is queued first and runs first, so the screen's form holds the edit.
    fn blurred(&self, input: &Entity<InputState>, window: &mut Window, cx: &mut Context<Self>) {
        let Some((index, cell)) = self.locate(input) else {
            return;
        };
        let Some(on_blur) = self.on_blur.clone() else {
            return;
        };
        let blur = KeyValueBlur {
            index,
            cell,
            rows: self.rows.clone(),
        };
        // After this update, so the callback may read or update this state.
        window.defer(cx, move |window, cx| on_blur(blur, window, cx));
    }

    fn locate(&self, input: &Entity<InputState>) -> Option<(usize, KeyValueCell)> {
        self.inputs.iter().enumerate().find_map(|(index, inputs)| {
            if &inputs.key == input {
                Some((index, KeyValueCell::Key))
            } else if &inputs.value == input {
                Some((index, KeyValueCell::Value))
            } else {
                None
            }
        })
    }
}
