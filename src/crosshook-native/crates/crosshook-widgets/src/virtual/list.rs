//! [`VirtualList`]: a culled list or grid on gpui's own `uniform_list` (fixed rows, grid rows)
//! and `list` (measured rows), with a keyboard cursor that joins the focus layer.

use std::ops::Range;
use std::rc::Rc;

use gpui::{
    canvas, div, list, prelude::FluentBuilder as _, px, uniform_list, AnyElement, App, ElementId,
    InteractiveElement as _, IntoElement, ListAlignment, ListState, MouseButton,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
};

use super::cursor::{self, Step};
use super::keys::{
    ActivateItem, CursorDown, CursorFirst, CursorLast, CursorLeft, CursorPageDown, CursorPageUp,
    CursorRight, CursorUp, LIST_CONTEXT,
};
pub use super::state::{GridSpec, ItemContext, Layout, VirtualListState};
use crate::focus::{A11y, FocusId, FocusLayer, FocusRing, Focusable, Role, Zone};
use crate::theme::Theme;

type RenderFn = Rc<dyn Fn(ItemContext, &mut Window, &mut App) -> AnyElement>;
type RangeFn = Rc<dyn Fn(Range<usize>, &mut Window, &mut App)>;
type IndexFn = Rc<dyn Fn(usize, &mut Window, &mut App)>;
type CursorFn = Rc<dyn Fn(usize, bool, &mut Window, &mut App)>;

/// A culled list or grid: only the items in view are built each frame, however many there are.
///
/// The list is one focus stop. While it has focus, the arrows, Page Up/Down and Home/End move a
/// cursor over every item, including ones that were never built, and scroll it into view; Enter
/// and Space activate it. A move off the edge (Up on the first row, Left at a row start) goes to
/// the focus layer, so focus continues to the next control. Bind the keys with
/// [`super::bind_keys`].
pub struct VirtualList {
    id: FocusId,
    zone: Zone,
    label: SharedString,
    state: VirtualListState,
    render: RenderFn,
    on_visible_range: Option<RangeFn>,
    on_activate: Option<IndexFn>,
    on_cursor: Option<CursorFn>,
    cursor_refresh: bool,
}

impl VirtualList {
    /// A list drawing `state`'s items with `render`. `label` names the list for screen readers.
    pub fn new(
        id: impl Into<FocusId>,
        label: impl Into<SharedString>,
        state: &VirtualListState,
        render: impl Fn(ItemContext, &mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            zone: Zone::Content,
            label: label.into(),
            state: state.clone(),
            render: Rc::new(render),
            on_visible_range: None,
            on_activate: None,
            on_cursor: None,
            cursor_refresh: true,
        }
    }

    pub fn zone(mut self, zone: Zone) -> Self {
        self.zone = zone;
        self
    }

    /// Runs after a frame whose built items differ from the last report's.
    pub fn on_visible_range(
        mut self,
        f: impl Fn(Range<usize>, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_visible_range = Some(Rc::new(f));
        self
    }

    /// Runs on Enter, Space or a click on an item.
    pub fn on_activate(mut self, f: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_activate = Some(Rc::new(f));
        self
    }

    /// Runs when a key or click moves the cursor. The flag is true for a Shift+click (extend a
    /// selection).
    pub fn on_cursor(mut self, f: impl Fn(usize, bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_cursor = Some(Rc::new(f));
        self
    }

    /// The cursor callback invalidates its owning view. Skip the full-window refresh
    /// so unchanged cached items can survive a selection change.
    pub fn cursor_notifies_view(mut self) -> Self {
        self.cursor_refresh = false;
        self
    }

    /// Builds the element and registers the list with `focus` for this frame.
    pub fn build(self, focus: &mut FocusLayer, window: &mut Window, cx: &mut App) -> AnyElement {
        let handle = focus.handle(&self.id, cx);
        let has_focus = handle.contains_focused(window, cx);
        let theme = cx.try_global::<Theme>().cloned().unwrap_or_default();
        let ring = FocusRing::from_theme(&theme);
        let state = self.state.clone();
        {
            let mut inner = state.0.borrow_mut();
            if has_focus && inner.cursor.is_none() && inner.count > 0 {
                inner.cursor = Some(inner.first_on_screen());
            }
            inner.measured_seen = None;
        }
        let (layout, count, cursor_at, columns, cell_width) = {
            let inner = state.0.borrow();
            (
                inner.layout,
                inner.count,
                inner.cursor,
                inner.columns,
                inner.cell_width,
            )
        };

        let cursor_refresh = self.cursor_refresh;
        let item = {
            let render = self.render.clone();
            let state = state.clone();
            let handle = handle.clone();
            let on_activate = self.on_activate.clone();
            let on_cursor = self.on_cursor.clone();
            let name: SharedString = format!("{}.item", self.id.as_str()).into();
            Rc::new(move |index: usize, window: &mut Window, cx: &mut App| {
                let at = cursor_at == Some(index);
                let ctx = ItemContext {
                    index,
                    cursor: at,
                    focused: at && has_focus,
                };
                let content = render(ctx, window, cx);
                let state = state.clone();
                let handle = handle.clone();
                let on_cursor = on_cursor.clone();
                let on_activate = on_activate.clone();
                div()
                    .id(ElementId::NamedInteger(name.clone(), index as u64))
                    .border(ring.width)
                    .rounded(ring.radius)
                    .border_color(if ctx.focused {
                        ring.color
                    } else {
                        gpui::transparent_black()
                    })
                    .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                        state.0.borrow_mut().cursor = Some(index);
                        handle.focus(window, cx);
                        if let Some(f) = &on_cursor {
                            f(index, event.modifiers.shift, window, cx);
                        }
                        if cursor_refresh {
                            window.refresh();
                        }
                    })
                    .when_some(on_activate, |el, f| {
                        el.on_click(move |event, window, cx| {
                            if !event.is_keyboard() {
                                f(index, window, cx);
                            }
                        })
                    })
                    .child(content)
            })
        };

        let list_id: SharedString = format!("{}.rows", self.id.as_str()).into();
        let body: AnyElement =
            match layout {
                Layout::Rows { height } => {
                    let state = state.clone();
                    let item = item.clone();
                    let scroll = state.0.borrow().scroll.clone();
                    vertical_only(uniform_list(list_id, count, move |range, window, cx| {
                        state.0.borrow_mut().visible = range.clone();
                        range
                            .map(|ix| item(ix, window, cx).h(height).w_full().into_any_element())
                            .collect::<Vec<_>>()
                    }))
                    .track_scroll(&scroll)
                    .size_full()
                    .into_any_element()
                }
                Layout::Grid(spec) => {
                    let state = state.clone();
                    let item = item.clone();
                    let scroll = state.0.borrow().scroll.clone();
                    let rows = cursor::row_count(count, columns);
                    vertical_only(uniform_list(list_id, rows, move |rows, window, cx| {
                        let items = cursor::items_in_rows(rows.clone(), columns, count);
                        state.0.borrow_mut().visible = items;
                        rows.map(|row| {
                            let cells = cursor::items_in_rows(row..row + 1, columns, count);
                            div()
                                .flex()
                                .gap(spec.gap)
                                .h(spec.row_height + spec.gap)
                                .pb(spec.gap)
                                .children(cells.map(|ix| {
                                    item(ix, window, cx).w(cell_width).h(spec.row_height)
                                }))
                                .into_any_element()
                        })
                        .collect::<Vec<_>>()
                    }))
                    .track_scroll(&scroll)
                    .size_full()
                    .into_any_element()
                }
                Layout::Measured => {
                    let measured = state.0.borrow().measured.clone();
                    let measured =
                        measured.unwrap_or_else(|| ListState::new(0, ListAlignment::Top, px(0.)));
                    let state = state.clone();
                    let item = item.clone();
                    list(measured, move |ix, window, cx| {
                        {
                            let mut inner = state.0.borrow_mut();
                            let seen = inner.measured_seen.get_or_insert(ix..ix + 1);
                            seen.start = seen.start.min(ix);
                            seen.end = seen.end.max(ix + 1);
                        }
                        item(ix, window, cx).w_full().into_any_element()
                    })
                    .size_full()
                    .into_any_element()
                }
            };

        // Prepaints after the list: reads what it built, reports the visible range, and measures
        // the viewport for grid columns and page size.
        let probe = {
            let state = state.clone();
            let on_range = self.on_visible_range.clone();
            canvas(
                move |bounds, window: &mut Window, cx: &mut App| {
                    let mut inner = state.0.borrow_mut();
                    if inner.layout == Layout::Measured {
                        inner.visible = inner.measured_seen.clone().unwrap_or(0..0);
                    }
                    if inner.count == 0 {
                        inner.visible = 0..0;
                    }
                    inner.viewport_height = bounds.size.height;
                    if let Layout::Grid(spec) = inner.layout {
                        let width = bounds.size.width.as_f32();
                        let columns = cursor::grid_columns(
                            width,
                            spec.min_cell_width.as_f32(),
                            spec.gap.as_f32(),
                        );
                        let gaps = spec.gap.as_f32() * (columns - 1) as f32;
                        let cell = px(((width - gaps) / columns as f32).max(0.));
                        if columns != inner.columns || cell != inner.cell_width {
                            inner.columns = columns;
                            inner.cell_width = cell;
                            // `refresh` is a no-op during prepaint; ask for the next frame.
                            window.defer(cx, |window, _| window.refresh());
                        }
                    }
                    let visible = inner.visible.clone();
                    if inner.reported.as_ref() != Some(&visible) {
                        inner.reported = Some(visible.clone());
                        if let Some(f) = on_range.clone() {
                            window.defer(cx, move |window, cx| f(visible, window, cx));
                        }
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
        };

        let on_cursor = self.on_cursor.clone();
        let step = move |step: Step| {
            let state = state.clone();
            let on_cursor = on_cursor.clone();
            move |window: &mut Window, cx: &mut App| match state.move_cursor(step) {
                Some(index) => {
                    if let Some(f) = &on_cursor {
                        f(index, false, window, cx);
                    }
                    if cursor_refresh {
                        window.refresh();
                    }
                }
                None => cx.propagate(),
            }
        };
        let activate = {
            let state = self.state.clone();
            let on_activate = self.on_activate.clone();
            move |_: &ActivateItem, window: &mut Window, cx: &mut App| match (
                state.cursor(),
                &on_activate,
            ) {
                (Some(index), Some(f)) => f(index, window, cx),
                _ => cx.propagate(),
            }
        };
        let wheel_state = self.state.clone();
        let role = match layout {
            Layout::Grid(_) => gpui::Role::Grid,
            _ => gpui::Role::List,
        };
        let (up, down, left, right) = (
            step(Step::Up),
            step(Step::Down),
            step(Step::Prev),
            step(Step::Next),
        );
        let (page_up, page_down, first, last) = (
            step(Step::PageUp),
            step(Step::PageDown),
            step(Step::First),
            step(Step::Last),
        );
        let content = div()
            .id(ElementId::Name(format!("{}.body", self.id.as_str()).into()))
            .role(role)
            .aria_label(self.label.clone())
            // The whole list's size, not the drawn rows': a screen reader reads it as the
            // list's item count (YAN-2808). A grid's count travels on its items instead.
            .when(role == gpui::Role::List && count > 0, |el| {
                el.aria_size_of_set(count)
            })
            .key_context(LIST_CONTEXT)
            .track_focus(&handle)
            .relative()
            .size_full()
            .on_action(move |_: &CursorUp, w, cx| up(w, cx))
            .on_action(move |_: &CursorDown, w, cx| down(w, cx))
            .on_action(move |_: &CursorLeft, w, cx| left(w, cx))
            .on_action(move |_: &CursorRight, w, cx| right(w, cx))
            .on_action(move |_: &CursorPageUp, w, cx| page_up(w, cx))
            .on_action(move |_: &CursorPageDown, w, cx| page_down(w, cx))
            .on_action(move |_: &CursorFirst, w, cx| first(w, cx))
            .on_action(move |_: &CursorLast, w, cx| last(w, cx))
            .on_action(activate)
            .on_scroll(move |_, window, _| {
                wheel_state.0.borrow_mut().user_scrolled = true;
                window.refresh();
            })
            .child(body)
            .child(probe);
        #[cfg(any(test, feature = "test-support"))]
        crate::a11y::snapshot::record_element(
            self.id.as_str().to_owned(),
            None,
            &content,
            has_focus,
            cx,
        );

        // The cursor item carries the visible ring; the list itself registers bounds only.
        let quiet = FocusRing {
            color: gpui::transparent_black(),
            ..ring
        };
        Focusable::new(
            self.id,
            self.zone,
            A11y::new(Role::ListItem, self.label.to_string()),
            content,
        )
        .presentational()
        .handle(handle)
        .ring(quiet)
        .fill()
        .build(focus, window, cx)
    }
}

/// Keeps a horizontal scroll from scrolling the list down: gpui turns a horizontal delta into a
/// vertical one for a vertical-only container unless it is restricted to the gesture's axis. A
/// sideways scroll over a list then reaches what scrolls sideways around it (a
/// [`VirtualTable::min_width`](super::VirtualTable::min_width) box), as in a browser (YAN-3244).
fn vertical_only(mut list: gpui::UniformList) -> gpui::UniformList {
    gpui::Styled::style(&mut list).restrict_scroll_to_axis = Some(true);
    list
}
