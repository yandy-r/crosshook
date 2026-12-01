//! [`Split`]: the per-frame builder that lays out the two panes and the focusable handle, and
//! routes pointer, touch, keyboard and screen-reader gestures to the [`SplitState`].

use std::rc::Rc;

use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, CursorStyle, Entity, Hsla,
    InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, Pixels, Point,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window,
};

use super::input::{capture, measure, Gestures, OnChange};
use super::model::{SplitChange, SplitModel};
use super::state::SplitState;
use super::{ToMax, ToMin, ToggleCollapse, TowardEnd, TowardStart, CONTEXT};
use crate::focus::{A11y, FocusLayer, Focusable, Role, Zone};
use crate::theme::{ColorToken, Theme};

/// The handle's thickness across the axis, in logical pixels, including the focus ring.
pub(crate) const HANDLE: f32 = 8.0;
/// The handle's thickness in controller mode: a larger touch and pointer target.
pub(crate) const HANDLE_CONTROLLER: f32 = 16.0;
/// The visible line's thickness, in logical pixels.
const LINE: f32 = 2.0;
/// The handle's accessible name when [`Split::label`] is not set.
const DEFAULT_LABEL: &str = "Resize pane";

/// The axis the two panes sit along.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Axis {
    /// Side by side; the handle is a vertical strip that moves along x.
    #[default]
    Horizontal,
    /// Stacked; the handle is a horizontal strip that moves along y.
    Vertical,
}

impl Axis {
    pub(super) fn along(self, point: Point<Pixels>) -> f32 {
        match self {
            Axis::Horizontal => f32::from(point.x),
            Axis::Vertical => f32::from(point.y),
        }
    }
}

/// Which pane's size the [`SplitModel`] holds; the other pane takes the remaining space.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SizedPane {
    /// The left (or top) pane; it grows as the handle moves right (or down).
    #[default]
    First,
    /// The right (or bottom) pane; it grows as the handle moves left (or up).
    Second,
}

impl SizedPane {
    /// +1 when moving the handle toward the end (right, down) grows this pane, -1 otherwise.
    fn growth(self) -> i32 {
        match self {
            SizedPane::First => 1,
            SizedPane::Second => -1,
        }
    }
}

/// The handle's thickness across the axis in logical pixels, by input mode.
fn handle_thickness(theme: &Theme) -> f32 {
    if theme.options().controller_mode {
        HANDLE_CONTROLLER
    } else {
        HANDLE
    }
}

/// The colour of the handle's line: the strong border at rest, the accent while dragging. Both
/// come from the theme, so high contrast swaps them.
pub(crate) fn line_color(theme: &Theme, dragging: bool) -> Hsla {
    theme.color(if dragging {
        ColorToken::Accent
    } else {
        ColorToken::BorderStrong
    })
}

/// A resizable two-pane split, built every frame from its [`SplitState`].
///
/// The handle has focus id `<id>.handle` and debug selector `split-handle:<id>`; the panes have
/// debug selectors `split-first:<id>` and `split-second:<id>`.
pub struct Split {
    id: SharedString,
    state: Entity<SplitState>,
    axis: Axis,
    sized: SizedPane,
    zone: Zone,
    label: SharedString,
    on_change: Option<OnChange>,
    first: Option<AnyElement>,
    second: Option<AnyElement>,
}

impl Split {
    pub fn new(id: impl Into<SharedString>, state: &Entity<SplitState>, axis: Axis) -> Self {
        Self {
            id: id.into(),
            state: state.clone(),
            axis,
            sized: SizedPane::First,
            zone: Zone::Content,
            label: DEFAULT_LABEL.into(),
            on_change: None,
            first: None,
            second: None,
        }
    }

    /// Which pane the model sizes (default [`SizedPane::First`]).
    pub fn sized(mut self, pane: SizedPane) -> Self {
        self.sized = pane;
        self
    }

    /// The handle's focus zone (default [`Zone::Content`]).
    pub fn zone(mut self, zone: Zone) -> Self {
        self.zone = zone;
        self
    }

    /// The handle's accessible name (default "Resize pane"), e.g. "Inspector width".
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = label.into();
        self
    }

    /// Called for every change. Live drag updates have `committed: false`; the drag's release
    /// and every keyboard, double-click or screen-reader gesture report `committed: true`.
    /// Gestures that change nothing report nothing. Persist only committed changes.
    pub fn on_change(mut self, f: impl Fn(SplitChange, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }

    /// The left (or top) pane's content.
    pub fn first(mut self, child: impl IntoElement) -> Self {
        self.first = Some(child.into_any_element());
        self
    }

    /// The right (or bottom) pane's content.
    pub fn second(mut self, child: impl IntoElement) -> Self {
        self.second = Some(child.into_any_element());
        self
    }

    /// Builds the element and registers the handle with `layer` for this frame.
    pub fn build(self, layer: &mut FocusLayer, window: &mut Window, cx: &mut App) -> AnyElement {
        let theme = cx.try_global::<Theme>().cloned().unwrap_or_default();
        let (model, dragging) = {
            let state = self.state.read(cx);
            (*state.model(), state.dragging())
        };
        let scale = f32::from(theme.scaled(1.0));
        let gestures = Gestures {
            state: self.state.clone(),
            on_change: self.on_change.clone(),
            axis: self.axis,
            growth: self.sized.growth(),
            scale,
        };
        let thickness = handle_thickness(&theme);
        let handle = self.handle(&model, dragging, &theme, gestures, layer, window, cx);

        let horizontal = self.axis == Axis::Horizontal;
        let id = self.id.clone();
        let sized_size = theme.scaled(model.drawn_size() as f32);
        let sized_pane = |child: Option<AnyElement>, selector: String| {
            (!model.collapsed()).then(|| {
                div()
                    .debug_selector(|| selector)
                    .flex_none()
                    .overflow_hidden()
                    .map(|el| {
                        if horizontal {
                            el.w(sized_size).h_full()
                        } else {
                            el.h(sized_size).w_full()
                        }
                    })
                    .children(child)
            })
        };
        let flex_pane = |child: Option<AnyElement>, selector: String| {
            Some(
                div()
                    .debug_selector(|| selector)
                    .flex_1()
                    .overflow_hidden()
                    .map(|el| {
                        if horizontal {
                            el.min_w(Pixels::ZERO).h_full()
                        } else {
                            el.min_h(Pixels::ZERO).w_full()
                        }
                    })
                    .children(child),
            )
        };
        let first_selector = format!("split-first:{id}");
        let second_selector = format!("split-second:{id}");
        let (first, second) = match self.sized {
            SizedPane::First => (
                sized_pane(self.first, first_selector),
                flex_pane(self.second, second_selector),
            ),
            SizedPane::Second => (
                flex_pane(self.first, first_selector),
                sized_pane(self.second, second_selector),
            ),
        };
        div()
            .id(gpui::ElementId::Name(format!("split:{id}").into()))
            .flex()
            .when(!horizontal, gpui::Styled::flex_col)
            .relative()
            .size_full()
            .overflow_hidden()
            .child(measure(self.state.clone(), self.axis, thickness, scale))
            .children(first)
            .child(handle)
            .children(second)
            .into_any_element()
    }

    /// The handle: a key-context wrapper (its keys win over the focus layer's while the handle is
    /// focused) around the focusable strip, plus the window-wide drag capture.
    #[allow(clippy::too_many_arguments)]
    fn handle(
        &self,
        model: &SplitModel,
        dragging: bool,
        theme: &Theme,
        gestures: Gestures,
        layer: &mut FocusLayer,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let horizontal = self.axis == Axis::Horizontal;
        let limits = model.limits();
        let collapsible = limits.collapsible();
        // A pane squeezed below its minimum by the container still reports an in-range value.
        let range_min = if collapsible {
            0
        } else {
            limits.min.min(model.drawn_size())
        };
        let mut a11y = A11y::new(Role::Slider, self.label.clone()).range(
            f64::from(model.drawn_size()),
            f64::from(range_min),
            f64::from(model.effective_max()),
            f64::from(limits.step),
        );
        if collapsible {
            a11y = a11y.expanded(!model.collapsed());
        }
        let thickness = theme.scaled(handle_thickness(theme));
        let line_width = theme.scaled(LINE);
        let line = div().bg(line_color(theme, dragging)).map(|el| {
            if horizontal {
                el.w(line_width).h_full()
            } else {
                el.h(line_width).w_full()
            }
        });
        let strip = div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(line);
        let (decrement, increment) = (gestures.clone(), gestures.clone());
        let (expand, collapse) = (gestures.clone(), gestures.clone());
        let orientation = if horizontal {
            // The handle of side-by-side panes is a vertical bar.
            gpui::Orientation::Vertical
        } else {
            gpui::Orientation::Horizontal
        };
        let focusable = Focusable::new(format!("{}.handle", self.id), self.zone, a11y, strip)
            .fill()
            .aria(move |el| {
                el.role(gpui::Role::Splitter)
                    .aria_orientation(orientation)
                    .on_a11y_action(gpui::AccessibleAction::Decrement, move |_, window, cx| {
                        decrement.step(-1, window, cx);
                    })
                    .on_a11y_action(gpui::AccessibleAction::Increment, move |_, window, cx| {
                        increment.step(1, window, cx);
                    })
                    // Range 0 stands for collapsed: the reader's expand and collapse reach it.
                    .when(collapsible, |el| {
                        el.on_a11y_action(gpui::AccessibleAction::Expand, move |_, window, cx| {
                            expand.gesture(SplitModel::expand, window, cx);
                        })
                        .on_a11y_action(
                            gpui::AccessibleAction::Collapse,
                            move |_, window, cx| {
                                collapse.gesture(SplitModel::collapse, window, cx);
                            },
                        )
                    })
            })
            .build(layer, window, cx);

        let toward = gestures.growth;
        let (start, end, min, max, toggle, press) = (
            gestures.clone(),
            gestures.clone(),
            gestures.clone(),
            gestures.clone(),
            gestures.clone(),
            gestures.clone(),
        );
        let cursor = if horizontal {
            CursorStyle::ResizeColumn
        } else {
            CursorStyle::ResizeRow
        };
        let selector = format!("split-handle:{}", self.id);
        div()
            .debug_selector(|| selector)
            .key_context(
                format!(
                    "{CONTEXT} {}",
                    if horizontal { "horizontal" } else { "vertical" }
                )
                .as_str(),
            )
            .relative()
            .flex_none()
            .map(|el| {
                if horizontal {
                    el.w(thickness).h_full().cursor_col_resize()
                } else {
                    el.h(thickness).w_full().cursor_row_resize()
                }
            })
            .hover(|style| style.bg(theme.color(ColorToken::AccentSoft)))
            .on_action(move |_: &TowardStart, window, cx| start.step(-toward, window, cx))
            .on_action(move |_: &TowardEnd, window, cx| end.step(toward, window, cx))
            .on_action(move |_: &ToMin, window, cx| min.gesture(SplitModel::set_to_min, window, cx))
            .on_action(move |_: &ToMax, window, cx| max.gesture(SplitModel::set_to_max, window, cx))
            .on_action(move |_: &ToggleCollapse, window, cx| {
                toggle.gesture(SplitModel::toggle_collapse, window, cx);
            })
            .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                press.press(event, window, cx);
            })
            .child(focusable)
            .child(capture(gestures, cursor))
            .into_any_element()
    }
}
