//! Selectable text (M1-44): read-only text the user can select with the mouse or keyboard and
//! copy, for the launch console, the launch preview and diagnostics.
//!
//! # Why a custom widget
//!
//! GPUI Kit ships a selectable text (`gpui_base::SelectableText`), but it only works under Kit's
//! `Root`, which draws its window-wide `TextSelectionLayer`, and it writes the clipboard itself.
//! The CrossHook shell does not use Kit's `Root`, and copies must go through the shell's
//! clipboard seam (`crosshook-ui`'s `platform::clipboard`, swapped for an in-memory clipboard in
//! tests). So [`SelectableText`] is a small read-only widget over gpui's own `StyledText`: the
//! selection is a pure model ([`TextSelection`]), drawn as a highlight, and a copy is reported
//! through [`SelectableText::on_copy`]. Selection moves by `char`; grapheme clusters made of
//! several chars (flags, combining accents) can be split by Shift+arrow, never by select-all,
//! a drag or a click.
//!
//! # Gestures
//!
//! - Drag with the left button to select; Shift+click extends from the anchor.
//! - With the text focused (Tab or a click): Shift+Left/Right by a character, Shift+Up/Down by a
//!   line, Shift+Home/End to the start or end, Ctrl+A for all ([`bind_keys`]).
//! - Ctrl+C, or Copy in the context menu ([`SelectableText::context_menu`]), reports the exact
//!   selected text to `on_copy`. With nothing selected, Ctrl+C propagates to the parent.
//!
//! # Untrusted text
//!
//! The widget draws and copies its text exactly. Owners showing untrusted text (game names,
//! process output) sanitize it first with [`crate::text`].
//!
//! # Many rows
//!
//! For text in a virtualized list, select whole rows instead: [`crate::r#virtual::LogView`] keeps
//! a row-range selection by sequence number, so copying thousands of lines reads them from its
//! ring buffer and never builds a row that is out of view. `SelectableText` is for one block of
//! text (a preview section, a diagnostic message) that is drawn whole.
//!
//! # State
//!
//! Runtime-only. The selection lives in [`SelectableTextState`], kept by the owning view; it is
//! never persisted.
//!
//! # Example
//!
//! ```no_run
//! use crosshook_widgets::focus::FocusLayer;
//! use crosshook_widgets::selectable::{SelectableText, SelectableTextState};
//! use gpui::{AnyElement, App, Window};
//!
//! /// `copy` writes through the shell's clipboard seam.
//! fn preview(
//!     state: &SelectableTextState,
//!     command: &str,
//!     copy: impl Fn(&str, &mut App) + 'static,
//!     focus: &mut FocusLayer,
//!     window: &mut Window,
//!     cx: &mut App,
//! ) -> AnyElement {
//!     SelectableText::new("preview.command", "Launch command", command.to_owned(), state)
//!         .on_copy(move |text, _, cx| copy(&text, cx))
//!         .build(focus, window, cx)
//! }
//! ```

mod keys;
mod model;

#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use gpui::{
    canvas, div, AnyElement, App, DispatchPhase, HighlightStyle, InteractiveElement as _,
    IntoElement as _, MouseButton, MouseMoveEvent, MouseUpEvent, ParentElement as _, Pixels, Point,
    SharedString, Styled as _, StyledText, TextLayout, Window,
};

pub use keys::{
    bind_keys, CopySelection, SelectAllText, SelectDown, SelectLeft, SelectRight, SelectToEnd,
    SelectToStart, SelectUp, SELECTABLE_CONTEXT,
};
pub use model::{Step, TextSelection};

use crate::focus::{A11y, FocusId, FocusLayer, Focusable, Role, Zone};
use crate::overlay::{context_menu, MenuItem, Overlays};
use crate::theme::{ColorToken, Theme};

/// Menu item ids of the context menu.
const MENU_COPY: &str = "copy";
const MENU_SELECT_ALL: &str = "select-all";

#[derive(Default)]
struct Inner {
    text: SharedString,
    selection: TextSelection,
    /// The layout of the last frame that was laid out, for mapping pointer positions to offsets.
    /// Set during prepaint, so it is never an unmeasured layout (a built but undrawn element
    /// leaves the previous one in place).
    layout: Option<TextLayout>,
    dragging: bool,
}

/// The selection of one [`SelectableText`], kept by the owning view across frames. Cloning
/// shares it.
#[derive(Clone, Default)]
pub struct SelectableTextState(Rc<RefCell<Inner>>);

impl SelectableTextState {
    /// The current selection, clamped to the text last drawn.
    pub fn selection(&self) -> TextSelection {
        self.0.borrow().selection
    }

    /// Selects `anchor..head` (byte offsets, either order) of the text last drawn.
    pub fn select(&self, anchor: usize, head: usize) {
        let mut inner = self.0.borrow_mut();
        inner.selection = TextSelection::new(anchor, head, &inner.text);
    }

    /// Selects all the text last drawn.
    pub fn select_all(&self) {
        let mut inner = self.0.borrow_mut();
        inner.selection = TextSelection::all(&inner.text);
    }

    /// Clears the selection.
    pub fn clear(&self) {
        self.0.borrow_mut().selection = TextSelection::default();
    }

    /// The selected text, exactly as drawn; `None` when nothing is selected.
    pub fn selected_text(&self) -> Option<String> {
        let inner = self.0.borrow();
        let selected = inner.selection.selected(&inner.text);
        (!selected.is_empty()).then(|| selected.to_owned())
    }

    fn set_text(&self, text: &SharedString) {
        let mut inner = self.0.borrow_mut();
        if inner.text != *text {
            inner.text = text.clone();
            let mut selection = inner.selection;
            selection.clamp(text);
            inner.selection = selection;
        }
    }

    fn update(&self, f: impl FnOnce(&mut TextSelection, &str)) {
        let mut inner = self.0.borrow_mut();
        let Inner {
            text, selection, ..
        } = &mut *inner;
        f(selection, text);
    }

    /// The text offset under `position` (window coordinates) in the last frame's layout.
    fn offset_at(&self, position: Point<Pixels>) -> Option<usize> {
        let inner = self.0.borrow();
        let layout = inner.layout.as_ref()?;
        Some(layout.index_for_position(position).unwrap_or_else(|i| i))
    }

    /// The offset one line above (`lines < 0`) or below the head, or `None` past the first or
    /// last line.
    fn offset_lines_away(&self, lines: f32) -> Option<usize> {
        let inner = self.0.borrow();
        let layout = inner.layout.as_ref()?;
        let head = layout.position_for_index(inner.selection.head())?;
        let line = layout.line_height();
        let bounds = layout.bounds();
        // Aim at the middle of the target line.
        let target = Point::new(head.x, head.y + line * lines + line / 2.0);
        if target.y < bounds.top() || target.y > bounds.bottom() {
            return None;
        }
        // Right of a shorter line, gpui answers `Err` with the end of that line: take it.
        Some(layout.index_for_position(target).unwrap_or_else(|i| i))
    }

    /// Extends the selection to the pointer while a drag is in progress.
    fn drag_to(&self, position: Point<Pixels>, window: &mut Window) {
        if !self.0.borrow().dragging {
            return;
        }
        if let Some(offset) = self.offset_at(position) {
            self.update(|selection, text| selection.extend_to(offset, text));
            window.refresh();
        }
    }
}

type CopyFn = Rc<dyn Fn(String, &mut Window, &mut App)>;

/// Read-only, selectable text. Build one per frame with the owner's [`SelectableTextState`].
///
/// It is one focus stop with [`Role::Text`]; the label names it for screen readers. Text style
/// (font, size, colour) is inherited from the parent, so wrap it in a monospace parent for logs
/// and commands.
#[must_use = "selectable text draws nothing until `build` is called"]
pub struct SelectableText {
    id: SharedString,
    label: SharedString,
    text: SharedString,
    state: SelectableTextState,
    zone: Zone,
    layer: u32,
    runs: Vec<(Range<usize>, HighlightStyle)>,
    on_copy: Option<CopyFn>,
    overlays: Option<Overlays>,
}

impl SelectableText {
    /// `id` must be unique in the window and stable across frames.
    pub fn new(
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        text: impl Into<SharedString>,
        state: &SelectableTextState,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            text: text.into(),
            state: state.clone(),
            zone: Zone::Content,
            layer: 0,
            runs: Vec::new(),
            on_copy: None,
            overlays: None,
        }
    }

    /// The focus zone (default [`Zone::Content`]).
    pub fn zone(mut self, zone: Zone) -> Self {
        self.zone = zone;
        self
    }

    /// The modal scope it belongs to, inside a modal ([`Zone::Overlay`] with the modal's
    /// `ModalCx::layer`); base zones use 0.
    pub fn layer(mut self, layer: u32) -> Self {
        self.layer = layer;
        self
    }

    /// Styles byte ranges of the text (syntax colours of a command). The ranges must be sorted,
    /// non-overlapping and on char boundaries; while a selection exists only the selection is
    /// highlighted.
    pub fn highlights(mut self, runs: Vec<(Range<usize>, HighlightStyle)>) -> Self {
        self.runs = runs;
        self
    }

    /// Receives the exact selected text on Ctrl+C or the menu's Copy. The owner writes it to the
    /// clipboard through the shell's clipboard seam; the widget never touches the clipboard.
    pub fn on_copy(mut self, f: impl Fn(String, &mut Window, &mut App) + 'static) -> Self {
        self.on_copy = Some(Rc::new(f));
        self
    }

    /// Adds a context menu (right click, Shift+F10 or the Menu key) with Select all, and Copy
    /// while something is selected and [`SelectableText::on_copy`] is set.
    pub fn context_menu(mut self, overlays: &Overlays) -> Self {
        self.overlays = Some(overlays.clone());
        self
    }

    /// The element.
    pub fn build(self, focus: &mut FocusLayer, window: &mut Window, cx: &mut App) -> AnyElement {
        let theme = Theme::global(cx);
        let state = self.state;
        state.set_text(&self.text);
        let selection = state.selection();
        let mut styled = StyledText::new(self.text.clone());
        if !selection.is_empty() {
            styled = styled.with_highlights([(
                selection.range(),
                HighlightStyle {
                    background_color: Some(theme.color(ColorToken::AccentSoft)),
                    ..HighlightStyle::default()
                },
            )]);
        } else if !self.runs.is_empty() {
            styled = styled.with_highlights(self.runs);
        }
        let layout = styled.layout().clone();

        let down = state.clone();
        let laid_out = state.clone();
        let dragged = state.clone();
        // Prepaints after `styled`, so the layout it records has been measured. While a drag is in
        // progress, it listens to the whole window: the selection keeps following the pointer
        // past the text and a release anywhere ends the drag.
        let probe = canvas(
            move |_, _, _| laid_out.0.borrow_mut().layout = Some(layout),
            move |_, _, window, _| {
                if !dragged.0.borrow().dragging {
                    return;
                }
                let moved = dragged.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, _| {
                    if phase == DispatchPhase::Bubble {
                        if event.pressed_button == Some(MouseButton::Left) {
                            moved.drag_to(event.position, window);
                        } else {
                            moved.0.borrow_mut().dragging = false;
                        }
                    }
                });
                let released = dragged.clone();
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, _| {
                    if phase == DispatchPhase::Bubble {
                        released.0.borrow_mut().dragging = false;
                    }
                });
            },
        )
        .absolute()
        .size_full();
        let text = div()
            .id(SharedString::from(format!("{}.text", self.id)))
            .relative()
            .cursor_text()
            .on_mouse_down(MouseButton::Left, move |event, window, _| {
                let Some(offset) = down.offset_at(event.position) else {
                    return;
                };
                let extend = event.modifiers.shift;
                down.update(|selection, text| {
                    if extend {
                        selection.extend_to(offset, text);
                    } else {
                        selection.collapse_to(offset, text);
                    }
                });
                down.0.borrow_mut().dragging = true;
                window.refresh();
            })
            .child(styled)
            .child(probe);

        let focusable = Focusable::new(
            FocusId::new(self.id.clone()),
            self.zone,
            // The text is the node's value, so a screen reader reads the content, not only the
            // label.
            A11y::new(Role::Text, self.label.clone()).value(self.text.to_string()),
            text,
        )
        .layer(self.layer)
        .build(focus, window, cx);

        let step = |step: Step, state: &SelectableTextState| {
            let state = state.clone();
            move |window: &mut Window| {
                state.update(|selection, text| selection.extend(step, text));
                window.refresh();
            }
        };
        let lines = |lines: f32, fallback: Step, state: &SelectableTextState| {
            let state = state.clone();
            move |window: &mut Window| {
                let target = state.offset_lines_away(lines);
                state.update(|selection, text| match target {
                    Some(offset) => selection.extend_to(offset, text),
                    None => selection.extend(fallback, text),
                });
                window.refresh();
            }
        };
        let left = step(Step::Left, &state);
        let right = step(Step::Right, &state);
        let start = step(Step::Start, &state);
        let end = step(Step::End, &state);
        let line_up = lines(-1.0, Step::Start, &state);
        let line_down = lines(1.0, Step::End, &state);
        let all = state.clone();
        let copy = copier(&state, self.on_copy.clone());

        let element = div()
            .key_context(SELECTABLE_CONTEXT)
            .on_action(move |_: &SelectLeft, window, _| left(window))
            .on_action(move |_: &SelectRight, window, _| right(window))
            .on_action(move |_: &SelectToStart, window, _| start(window))
            .on_action(move |_: &SelectToEnd, window, _| end(window))
            .on_action(move |_: &SelectUp, window, _| line_up(window))
            .on_action(move |_: &SelectDown, window, _| line_down(window))
            .on_action(move |_: &SelectAllText, window, _| {
                all.select_all();
                window.refresh();
            })
            .on_action(move |_: &CopySelection, window, cx| {
                if !copy(window, cx) {
                    cx.propagate();
                }
            })
            .child(focusable);

        match self.overlays {
            Some(overlays) => {
                let menu_state = state.clone();
                let chosen_state = state.clone();
                let can_copy = self.on_copy.is_some();
                let menu_copy = copier(&state, self.on_copy);
                context_menu(
                    &overlays,
                    SharedString::from(format!("{}.menu", self.id)),
                    element,
                    move |_, _| {
                        let mut items = Vec::with_capacity(2);
                        if can_copy && menu_state.selected_text().is_some() {
                            items.push(MenuItem::action(MENU_COPY, "Copy"));
                        }
                        items.push(MenuItem::action(MENU_SELECT_ALL, "Select all"));
                        items
                    },
                    move |item, window, cx| match item {
                        MENU_COPY => {
                            menu_copy(window, cx);
                        }
                        MENU_SELECT_ALL => {
                            chosen_state.select_all();
                            window.refresh();
                        }
                        _ => {}
                    },
                )
            }
            None => element.into_any_element(),
        }
    }
}

/// A copy of the selection through `on_copy`; returns whether anything was copied.
fn copier(
    state: &SelectableTextState,
    on_copy: Option<CopyFn>,
) -> impl Fn(&mut Window, &mut App) -> bool + 'static {
    let state = state.clone();
    move |window, cx| match (state.selected_text(), &on_copy) {
        (Some(text), Some(on_copy)) => {
            on_copy(text, window, cx);
            true
        }
        _ => false,
    }
}
