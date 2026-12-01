//! [`VirtualListState`]: what a [`super::VirtualList`] keeps across frames (count, cursor,
//! scroll position, the visible range) and its layouts.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use gpui::{point, px, ListAlignment, ListState, Pixels, ScrollStrategy, UniformListScrollHandle};

use super::cursor::{self, Step};

/// Extra height `list` lays out above and below the viewport in [`Layout::Measured`], so rows do
/// not pop in while scrolling.
const MEASURED_OVERDRAW: f32 = 120.0;

/// How a [`super::VirtualList`] lays its items out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Layout {
    /// One item per row, every row `height` tall. The cheapest layout: nothing is measured.
    Rows { height: Pixels },
    /// One item per row, each as tall as it lays out. Rows are measured as they come into view.
    Measured,
    /// Cards in as many columns of at least `min_cell_width` as fit, for the library grid.
    Grid(GridSpec),
}

/// A grid of cards.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridSpec {
    pub min_cell_width: Pixels,
    pub row_height: Pixels,
    pub gap: Pixels,
}

/// What an item renderer knows about the item it builds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemContext {
    pub index: usize,
    /// The keyboard cursor is on this item.
    pub cursor: bool,
    /// The cursor is on this item and the list has focus.
    pub focused: bool,
}

pub(super) struct Inner {
    pub(super) layout: Layout,
    pub(super) count: usize,
    pub(super) cursor: Option<usize>,
    pub(super) columns: usize,
    pub(super) cell_width: Pixels,
    pub(super) viewport_height: Pixels,
    pub(super) scroll: UniformListScrollHandle,
    pub(super) measured: Option<ListState>,
    /// Items the last frame built (for measured rows, including the overdraw).
    pub(super) visible: Range<usize>,
    /// Smallest and largest item a measured frame built so far.
    pub(super) measured_seen: Option<Range<usize>>,
    pub(super) reported: Option<Range<usize>>,
    pub(super) user_scrolled: bool,
}

/// The state of one [`super::VirtualList`], kept by the view across frames. Cloning shares it.
#[derive(Clone)]
pub struct VirtualListState(pub(super) Rc<RefCell<Inner>>);

impl VirtualListState {
    pub fn new(layout: Layout, count: usize) -> Self {
        let measured = (layout == Layout::Measured)
            .then(|| ListState::new(count, ListAlignment::Top, px(MEASURED_OVERDRAW)));
        Self(Rc::new(RefCell::new(Inner {
            layout,
            count,
            cursor: None,
            columns: 1,
            cell_width: px(0.),
            viewport_height: px(0.),
            scroll: UniformListScrollHandle::new(),
            measured,
            visible: 0..0,
            measured_seen: None,
            reported: None,
            user_scrolled: false,
        })))
    }

    pub fn layout(&self) -> Layout {
        self.0.borrow().layout
    }

    pub fn count(&self) -> usize {
        self.0.borrow().count
    }

    /// Changes the item count. The cursor is clamped to the new last item.
    pub fn set_count(&self, count: usize) {
        let mut inner = self.0.borrow_mut();
        let old = inner.count;
        if old == count {
            return;
        }
        inner.count = count;
        inner.cursor = inner
            .cursor
            .and_then(|c| count.checked_sub(1).map(|last| c.min(last)));
        if let Some(state) = &inner.measured {
            if count > old {
                state.splice(old..old, count - old);
            } else {
                // Splicing (not `reset`) keeps the scroll anchor.
                state.splice(count..old, 0);
            }
        }
    }

    /// Changes the row height of a [`Layout::Rows`] list (the UI scale changed).
    pub fn set_row_height(&self, height: Pixels) {
        if let Layout::Rows { height: h } = &mut self.0.borrow_mut().layout {
            *h = height;
        }
    }

    /// Accounts for `removed` items taken off the front (a log evicting its oldest lines): the
    /// cursor and, for fixed rows, the scroll position stay on the same items. Call before
    /// [`Self::set_count`].
    pub fn remove_front(&self, removed: usize) {
        if removed == 0 {
            return;
        }
        let mut inner = self.0.borrow_mut();
        inner.cursor = cursor::shift_front(inner.cursor, removed);
        match inner.layout {
            Layout::Rows { height } => {
                let handle = inner.scroll.0.borrow().base_handle.clone();
                let offset = handle.offset();
                let y = (offset.y + height * removed as f32).min(px(0.));
                handle.set_offset(point(offset.x, y));
            }
            Layout::Measured => {
                if let Some(state) = &inner.measured {
                    state.splice(0..removed.min(inner.count), 0);
                    inner.count = inner.count.saturating_sub(removed);
                }
            }
            Layout::Grid(_) => {}
        }
    }

    /// Where the keyboard cursor is.
    pub fn cursor(&self) -> Option<usize> {
        self.0.borrow().cursor
    }

    /// Puts the cursor on `index` (clamped) and scrolls it into view.
    pub fn set_cursor(&self, index: Option<usize>) {
        let index = {
            let mut inner = self.0.borrow_mut();
            let index = index.and_then(|i| inner.count.checked_sub(1).map(|last| i.min(last)));
            inner.cursor = index;
            index
        };
        if let Some(index) = index {
            self.scroll_to(index);
        }
    }

    /// Moves the cursor by `step`. Returns the new cursor, or `None` when the move leaves the list
    /// (the focus layer then moves focus on). A list without a cursor gets one on its first
    /// visible item.
    pub fn move_cursor(&self, step: Step) -> Option<usize> {
        let next = {
            let inner = self.0.borrow();
            if inner.count == 0 {
                return None;
            }
            match inner.cursor {
                None => Some(inner.first_on_screen()),
                Some(c) => cursor::step(c, inner.count, inner.columns, inner.page_rows(), step),
            }
        };
        if next.is_some() {
            self.set_cursor(next);
        }
        next
    }

    /// Scrolls `index` into view, the least distance needed.
    pub fn scroll_to(&self, index: usize) {
        let inner = self.0.borrow();
        match inner.layout {
            Layout::Rows { .. } => inner.scroll.scroll_to_item(index, ScrollStrategy::Nearest),
            Layout::Grid(_) => inner
                .scroll
                .scroll_to_item(index / inner.columns.max(1), ScrollStrategy::Nearest),
            Layout::Measured => {
                if let Some(state) = &inner.measured {
                    // Revealing needs the heights of the rows in between, and only built rows
                    // are measured: a jump past them puts the row at the top instead.
                    if inner.visible.contains(&index) {
                        state.scroll_to_reveal_item(index);
                    } else {
                        state.scroll_to(gpui::ListOffset {
                            item_ix: index,
                            offset_in_item: px(0.),
                        });
                    }
                }
            }
        }
    }

    /// The vertical offset of a fixed-height grid or list in pixels.
    pub fn fixed_scroll_offset(&self) -> Option<Pixels> {
        let inner = self.0.borrow();
        (!matches!(inner.layout, Layout::Measured))
            .then(|| inner.scroll.0.borrow().base_handle.offset().y)
    }

    /// Restores a fixed-height viewport and cursor together. Updating the
    /// cursor separately would reveal its row and override the saved offset.
    pub fn restore_fixed_viewport(&self, offset: Pixels, cursor: Option<usize>) {
        let mut inner = self.0.borrow_mut();
        if !matches!(inner.layout, Layout::Measured) {
            inner.cursor = cursor.filter(|index| *index < inner.count);
            let mut scroll = inner.scroll.0.borrow_mut();
            scroll.deferred_scroll_to_item = None;
            let handle = &scroll.base_handle;
            handle.set_offset(point(handle.offset().x, offset));
        }
    }

    /// Scrolls by `delta` pixels (positive moves down the list), for a held D-pad or a scripted
    /// scroll.
    pub fn scroll_by(&self, delta: Pixels) {
        let inner = self.0.borrow();
        match &inner.measured {
            Some(state) => state.scroll_by(delta),
            None => {
                let handle = inner.scroll.0.borrow().base_handle.clone();
                let offset = handle.offset();
                let max = handle.max_offset().y;
                let y = (offset.y - delta).clamp(-max, px(0.));
                handle.set_offset(point(offset.x, y));
            }
        }
    }

    /// Scrolls to the last item.
    pub fn scroll_to_end(&self) {
        let inner = self.0.borrow();
        match &inner.measured {
            Some(state) => state.scroll_to_end(),
            None => inner.scroll.scroll_to_bottom(),
        }
    }

    /// Whether the view shows the end of the list (also when it is too short to scroll).
    pub fn is_at_end(&self) -> bool {
        let inner = self.0.borrow();
        match &inner.measured {
            // gpui answers `None` while rows are unmeasured, which says nothing about the end.
            Some(state) => inner.count == 0 || state.is_scrolled_to_end().unwrap_or(false),
            None => inner.scroll.is_scrolled_to_end().unwrap_or(true),
        }
    }

    /// Items the last frame built: the range the M1-21 image pipeline loads art for. Measured
    /// rows include the overdraw.
    pub fn visible_range(&self) -> Range<usize> {
        self.0.borrow().visible.clone()
    }

    /// Grid columns in the last frame (1 for rows).
    pub fn columns(&self) -> usize {
        self.0.borrow().columns
    }

    /// Whether the user scrolled with the wheel or touchpad since the last call.
    pub fn take_user_scrolled(&self) -> bool {
        std::mem::take(&mut self.0.borrow_mut().user_scrolled)
    }
}

impl Inner {
    /// The first item on screen (for measured rows, not the overdraw above it).
    pub(super) fn first_on_screen(&self) -> usize {
        let first = match &self.measured {
            Some(state) => state.logical_scroll_top().item_ix,
            None => self.visible.start,
        };
        first.min(self.count.saturating_sub(1))
    }

    fn page_rows(&self) -> usize {
        let row = match self.layout {
            Layout::Rows { height } => height,
            Layout::Grid(spec) => spec.row_height + spec.gap,
            // The built range includes the overdraw above and below; take half as a page.
            Layout::Measured => return (self.visible.len() / 2).max(1),
        };
        if row <= px(0.) {
            return 1;
        }
        ((self.viewport_height / row).floor() as usize).max(1)
    }
}
