//! Finding a window's overlays from a widget: [`Overlays::for_window`].
//!
//! [`Overlays::attach`] records the host against its window, so a widget built deep inside a view
//! (a select opening its list) can reach the window's overlays without every view threading the
//! handle through. The record holds a weak handle, so it never keeps a host alive, and dead
//! records are dropped whenever a host is recorded.

use std::collections::HashMap;

use gpui::{App, Global, Window, WindowId};

use super::api::{Overlays, WeakOverlays};

/// The overlays of each window whose root view called [`Overlays::attach`].
#[derive(Default)]
struct WindowOverlays(HashMap<WindowId, WeakOverlays>);

impl Global for WindowOverlays {}

impl Overlays {
    /// The overlays attached to `window`, or `None` when its root view attached none (or they
    /// are gone).
    pub fn for_window(window: &Window, cx: &App) -> Option<Overlays> {
        let id = window.window_handle().window_id();
        cx.try_global::<WindowOverlays>()?.0.get(&id)?.upgrade()
    }

    /// Records these overlays as `window`'s; a later call for the same window replaces them.
    pub(in crate::overlay) fn record_window(&self, window: &Window, cx: &mut App) {
        let id = window.window_handle().window_id();
        let windows = &mut cx.default_global::<WindowOverlays>().0;
        windows.retain(|_, overlays| overlays.upgrade().is_some());
        windows.insert(id, self.downgrade());
    }
}
