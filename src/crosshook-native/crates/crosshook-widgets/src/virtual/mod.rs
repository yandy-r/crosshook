//! Virtualized widgets: [`VirtualList`](crate::virtual::VirtualList) (rows, measured rows or a
//! card grid), [`LogView`](crate::virtual::LogView) (a ring-buffered console) and
//! [`VirtualTable`](crate::virtual::VirtualTable) (sortable columns over a culled list).
//!
//! Nothing here scales with the data: each frame builds only the items in view, built on gpui's
//! own culled `uniform_list` and `list` (ADR-0006, addendum M1-18). Each widget splits into a
//! toolkit-free model ([`cursor`](crate::virtual::cursor), [`ring`](crate::virtual::ring),
//! [`sort`](crate::virtual::sort)) with unit tests and a thin gpui layer.
//!
//! # Keyboard and focus
//!
//! A list, grid or table is one focus stop in the focus layer. While it has focus, its own keys
//! ([`bind_keys`](crate::virtual::bind_keys)) move a cursor over every item, including ones
//! that are not built yet, and scroll it into view. A move off the edge propagates to the
//! layer, so focus continues to the next control.
//!
//! # State
//!
//! Runtime-only. Ring buffers, cursors and sort orders are never persisted; log files stay on
//! disk as before.

pub mod cursor;
mod keys;
mod list;
pub mod log_view;
pub mod ring;
mod side;
pub mod sort;
mod state;
pub mod table;

pub use keys::{bind_keys, ActivateItem, LIST_CONTEXT, LOG_CONTEXT};
pub use list::{GridSpec, ItemContext, Layout, VirtualList, VirtualListState};
pub use log_view::{LogView, LogViewState};
pub use ring::{LevelFilter, LogChunk, LogLevel, LogLine, LogRing};
pub use sort::{SortDirection, SortState};
pub use table::{Column, ColumnWidth, VirtualTable, VirtualTableState};

#[cfg(test)]
mod gpui_tests;
#[cfg(test)]
mod side_scroll_tests;
