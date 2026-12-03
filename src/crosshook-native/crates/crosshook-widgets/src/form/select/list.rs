//! The pieces [`super::Select`] and [`crate::form::Combobox`] share: the trigger box, the popup
//! list's open and highlight state ([`Popup`]) and the list element ([`render`]).

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    anchored, canvas, deferred, div, point, prelude::FluentBuilder as _, px, AnyElement, App,
    Bounds, Div, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, Styled, Window,
};

use super::matching::{moved, Move};
use crate::icons::Icon;
use crate::theme::styles::{self, IconSize, SurfaceKind, TextRole};
use crate::theme::{ColorToken, LengthToken, Theme};

/// Height of the list outside controller mode, in logical pixels; longer lists scroll.
const MAX_HEIGHT: f32 = 280.0;

/// Whether a list is open, which row is highlighted, and where its trigger was last drawn.
pub(in crate::form) struct Popup {
    open: bool,
    highlighted: Option<usize>,
    scroll: ScrollHandle,
    trigger: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl Default for Popup {
    fn default() -> Self {
        Self {
            open: false,
            highlighted: None,
            scroll: ScrollHandle::new(),
            trigger: Rc::default(),
        }
    }
}

impl Popup {
    pub(in crate::form) fn is_open(&self) -> bool {
        self.open
    }

    pub(in crate::form) fn highlighted(&self) -> Option<usize> {
        self.highlighted
    }

    /// Opens the list with row `highlighted` highlighted.
    pub(in crate::form) fn open(&mut self, highlighted: Option<usize>) {
        self.open = true;
        self.highlight(highlighted);
    }

    pub(in crate::form) fn close(&mut self) {
        self.open = false;
        self.highlighted = None;
    }

    /// Highlights row `row` and scrolls it into view.
    pub(in crate::form) fn highlight(&mut self, row: Option<usize>) {
        self.highlighted = row;
        if let Some(row) = row {
            self.scroll.scroll_to_item(row);
        }
    }

    /// Moves the highlight from `from` (the effective highlight) by `mv`, skipping disabled rows.
    pub(in crate::form) fn step(&mut self, disabled: &[bool], from: Option<usize>, mv: Move) {
        self.highlight(moved(disabled, from, mv));
    }

    /// An invisible element filling its (relative) parent that records the trigger's bounds, so
    /// the list can match its width and controller mode can align with it.
    pub(in crate::form) fn probe(&self) -> impl IntoElement {
        let trigger = self.trigger.clone();
        canvas(
            move |bounds, _, _| trigger.set(Some(bounds)),
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// The trigger's bounds when it was last drawn.
    pub(in crate::form) fn trigger(&self) -> Option<Bounds<Pixels>> {
        self.trigger.get()
    }

    /// Whether `position` (window coordinates) is on the trigger.
    pub(in crate::form) fn on_trigger(&self, position: gpui::Point<Pixels>) -> bool {
        self.trigger.get().is_some_and(|b| b.contains(&position))
    }
}

/// The closed control's box: the input style (danger border when `invalid`, dimmed when
/// `disabled`) as a row. Callers add the value or text field, then a [`chevron`].
pub(in crate::form) fn trigger_box(theme: &Theme, invalid: bool, disabled: bool) -> Div {
    let style = styles::input(theme);
    style
        .apply(div())
        .when(invalid, |el| el.border_color(style.border_invalid))
        .when(disabled, |el| el.opacity(0.5))
        .relative()
        .flex()
        .items_center()
        .gap(theme.spacing(8.0))
}

/// The chevron at the end of a [`trigger_box`].
pub(in crate::form) fn chevron(theme: &Theme) -> impl IntoElement {
    styles::icon(
        theme,
        Icon::ChevronDown,
        IconSize::Sm,
        ColorToken::TextMuted,
    )
}

/// One option as the list draws it.
pub(in crate::form) struct Row {
    /// The option's index in the widget's options (used in debug selectors and picks).
    pub index: usize,
    pub label: SharedString,
    pub disabled: bool,
    pub selected: bool,
}

type PickFn = Rc<dyn Fn(usize, &mut Window, &mut App)>;
type DismissFn = Rc<dyn Fn(gpui::Point<Pixels>, &mut Window, &mut App)>;

/// What [`render`] draws.
pub(in crate::form) struct List {
    /// `"select"` or `"combobox"`: the prefix of the debug selectors `<kind>-list:<id>` and
    /// `<kind>-option:<id>:<index>`.
    pub kind: &'static str,
    pub id: SharedString,
    pub label: SharedString,
    pub rows: Vec<Row>,
    /// The highlighted row (a position in `rows`).
    pub highlighted: Option<usize>,
    /// Runs with the option index when an enabled row is clicked.
    pub on_pick: PickFn,
    /// Runs with the click position on a mouse down outside the list.
    pub on_dismiss: DismissFn,
}

/// The open list, drawn on top of everything below its trigger, or in controller mode as a
/// full-height list from the top of the window with touch-sized rows.
pub(in crate::form) fn render(popup: &Popup, list: List, window: &Window, cx: &App) -> AnyElement {
    let theme = crate::form::theme(cx);
    let controller = theme.options().controller_mode;
    let trigger = popup.trigger.get();
    let row_height = theme.length(if controller {
        LengthToken::TouchTargetMin
    } else {
        LengthToken::TouchTargetCompact
    });
    let List {
        kind,
        id,
        label,
        rows,
        highlighted,
        on_pick,
        on_dismiss,
    } = list;
    let items = rows.into_iter().enumerate().map(|(row, option)| {
        let index = option.index;
        let pick = on_pick.clone();
        let selector = format!("{kind}-option:{id}:{index}");
        let text = if option.disabled {
            ColorToken::TextSubtle
        } else {
            ColorToken::Text
        };
        div()
            .id(gpui::ElementId::Name(selector.clone().into()))
            .role(gpui::Role::ListBoxOption)
            .aria_label(option.label.clone())
            .aria_selected(option.selected)
            .debug_selector(move || selector.clone())
            .flex()
            .items_center()
            .min_h(row_height)
            .px(theme.spacing(if controller { 18.0 } else { 12.0 }))
            .rounded(theme.length(LengthToken::RadiusSm))
            .text_color(theme.color(text))
            .when(option.selected, |el| el.font_weight(gpui::FontWeight::BOLD))
            .when(highlighted == Some(row), |el| {
                el.bg(theme.color(ColorToken::AccentSoft))
            })
            .when(!option.disabled, |el| {
                el.cursor_pointer()
                    .on_click(move |_, window, cx| pick(index, window, cx))
            })
            .child(option.label)
    });
    let selector = format!("{kind}-list:{id}");
    let surface = styles::surface(&theme, SurfaceKind::Elevated);
    let body = styles::text(&theme, TextRole::Body).apply(surface.apply(div()));
    let width = trigger.map(|b| b.size.width);
    let list = body
        .id(gpui::ElementId::Name(selector.clone().into()))
        .role(gpui::Role::ListBox)
        .aria_label(label)
        .debug_selector(move || selector.clone())
        // Clicks on the list must not reach (and focus) the elements under it, which would blur
        // the trigger and close the list.
        .occlude()
        .track_scroll(&popup.scroll)
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .when_some(width, Styled::min_w)
        .map(|el| {
            if controller {
                el.h(window.viewport_size().height)
            } else {
                el.max_h(theme.scaled(MAX_HEIGHT))
            }
        })
        .on_mouse_down_out(move |event, window, cx| on_dismiss(event.position, window, cx))
        .children(items);
    let placed = match (controller, trigger) {
        (true, Some(b)) => anchored().position(point(b.origin.x, px(0.))),
        (true, None) => anchored().position(point(px(0.), px(0.))),
        (false, _) => anchored().snap_to_window(),
    };
    deferred(placed.child(list))
        .with_priority(1)
        .into_any_element()
}
