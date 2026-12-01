//! [`MultilineState`]: the GPUI Kit textarea behind a [`super::MultilineField`], its max length
//! and this frame's callbacks.

use std::rc::Rc;

use gpui::{
    App, AppContext as _, Context, Entity, EntityInputHandler as _, Focusable as _, SharedString,
    Subscription, Window,
};
use gpui_component::input::{InputEvent, TextareaState};

use super::clip::clip_edit;

pub(super) type ChangeFn = Rc<dyn Fn(String, &mut Window, &mut App)>;
pub(super) type EventFn = Rc<dyn Fn(&mut Window, &mut App)>;

/// What a [`super::MultilineField`] hands its state each frame.
pub(super) struct Frame<'a> {
    pub value: &'a str,
    pub placeholder: Option<&'a SharedString>,
    pub rows: usize,
    pub max_length: Option<usize>,
    pub on_change: Option<ChangeFn>,
    pub on_blur: Option<EventFn>,
}

/// Ephemeral UI state of a [`super::MultilineField`]: the GPUI Kit textarea (text, caret,
/// selection, IME composition, undo), the max length and this frame's callbacks. A screen creates
/// it once with `cx.new(|cx| MultilineState::new(window, cx))` and keeps it; the value itself
/// lives in the screen's form.
pub struct MultilineState {
    pub(super) textarea: Entity<TextareaState>,
    placeholder: Option<SharedString>,
    rows: usize,
    max_length: Option<usize>,
    on_change: Option<ChangeFn>,
    on_blur: Option<EventFn>,
    /// The value of the last frame, or the last one reported since.
    known: String,
    _subscription: Subscription,
}

impl MultilineState {
    /// A fresh, empty state with [`super::DEFAULT_ROWS`] rows.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let textarea = cx.new(|cx| TextareaState::new(window, cx).rows(super::DEFAULT_ROWS));
        let subscription = cx.subscribe_in(&textarea, window, Self::on_input);
        Self {
            textarea,
            placeholder: None,
            rows: super::DEFAULT_ROWS,
            max_length: None,
            on_change: None,
            on_blur: None,
            known: String::new(),
            _subscription: subscription,
        }
    }

    /// The text the field shows now (the user's latest edit, already cut to the max length).
    pub fn value(&self, cx: &App) -> String {
        self.textarea.read(cx).text().to_string()
    }

    /// Whether the field's textarea holds keyboard focus.
    pub(super) fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.textarea.read(cx).focus_handle(cx).is_focused(window)
    }

    /// Takes this frame's settings and callbacks, and shows `frame.value` unless it is only the
    /// echo of the user's typing.
    pub(super) fn sync(&mut self, frame: Frame<'_>, window: &mut Window, cx: &mut Context<Self>) {
        self.on_change = frame.on_change;
        self.on_blur = frame.on_blur;
        self.max_length = frame.max_length;
        if self.placeholder.as_ref() != frame.placeholder {
            self.placeholder = frame.placeholder.cloned();
            let text = self.placeholder.clone().unwrap_or_default();
            self.textarea
                .update(cx, |state, cx| state.set_placeholder(text, window, cx));
        }
        if self.rows != frame.rows {
            self.rows = frame.rows;
            self.textarea
                .update(cx, |state, cx| state.set_rows(frame.rows, cx));
        }
        show_text(&self.textarea, frame.value, &self.known, window, cx);
        if self.known != frame.value {
            frame.value.clone_into(&mut self.known);
        }
    }

    /// Inserts a literal tab at the caret (replacing a selection) when it fits the max length (Ctrl+Tab with
    /// [`super::MultilineField::allow_tab`]). The edit is reported like typing.
    pub(super) fn insert_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // An insertion that does not fit (no room, no selection to replace) is cut by `on_input`.
        self.textarea
            .update(cx, |state, cx| state.insert("\t", window, cx));
    }

    fn on_input(
        &mut self,
        textarea: &Entity<TextareaState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {}
            // The textarea's own blur, so it is reported once, when it happens, even if the
            // field is not drawn in the next frame.
            InputEvent::Blur => {
                if let Some(on_blur) = self.on_blur.clone() {
                    window.defer(cx, move |window, cx| on_blur(window, cx));
                }
                return;
            }
            // Enter inserts a newline; there is no submit on a multi-line field.
            InputEvent::PressEnter { .. } | InputEvent::Focus => return,
        }
        let mut value = textarea.read(cx).text().to_string();
        if let Some(max) = self.max_length {
            // Mid-composition the IME owns the marked text; the max length applies to what it
            // commits, which arrives as another change.
            let composing = textarea.update(cx, |state, cx| {
                state.marked_text_range(window, cx).is_some()
            });
            if composing && value.chars().count() > max {
                return;
            }
            if let Some((clipped, caret)) =
                clip_edit(&self.known, &value, max, Some(textarea.read(cx).cursor()))
            {
                textarea.update(cx, |state, cx| {
                    // `set_value` emits no change, so this handler does not run again. It also
                    // clears the undo history: undoing into an over-long text would only be cut
                    // again.
                    state.set_value(clipped.clone(), window, cx);
                    state.set_selected_range(caret..caret, cx);
                });
                value = clipped;
            }
        }
        if value == self.known {
            // A cut edit that changed nothing (typing at the limit).
            return;
        }
        value.clone_into(&mut self.known);
        if let Some(on_change) = self.on_change.clone() {
            // After this update, so the callback may read or update this state.
            window.defer(cx, move |window, cx| on_change(value, window, cx));
        }
    }
}

/// Makes the textarea show `text`. A focused textarea (the user is typing in it) keeps its text
/// and caret when `text` is only an echo of the user's own edit, i.e. equals `known`, the value
/// last seen or reported; any other `text` is an outside change (a reset, a load) and replaces
/// the textarea's text even while it is focused. The `TextareaState` twin of
/// `crate::form::show_text`.
fn show_text(
    textarea: &Entity<TextareaState>,
    text: &str,
    known: &str,
    window: &mut Window,
    cx: &mut App,
) {
    let state = textarea.read(cx);
    // Compared on the text rope: no copy of the text per frame.
    if state.text() == text {
        return;
    }
    if known == text && state.focus_handle(cx).is_focused(window) {
        return;
    }
    textarea.update(cx, |state, cx| state.set_value(text.to_owned(), window, cx));
}
