//! The layout structure and the resizable regions: the sidebar collapse, the inspector width
//! and the console drawer height, and their persistence.

use gpui::Context;

use super::super::layout::{LayoutKey, ShellLayout};
use super::{DragKind, Shell};

impl Shell {
    /// Rebuilds the layout structure if the window size crossed a threshold or the route or
    /// collapse preference changed. Returns the structure for this frame.
    pub(super) fn ensure_layout(&mut self, viewport: (f32, f32)) -> ShellLayout {
        let key = LayoutKey::from_viewport(viewport.0, viewport.1);
        let route = self.route().info();
        let next = ShellLayout::compute(key, route, self.prefs.sidebar_collapsed);
        match self.layout {
            Some(current) if current == next => current,
            _ => {
                self.relayouts += 1;
                tracing::debug!(bucket = key.bucket.as_str(), ?next, "shell layout");
                self.layout = Some(next);
                next
            }
        }
    }

    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.prefs.sidebar_collapsed = !self.prefs.sidebar_collapsed;
        self.persist();
        cx.notify();
    }

    /// Sets the inspector width (logical pixels, clamped). Persists when `commit`.
    pub(super) fn set_inspector_width(&mut self, width: i64, commit: bool, cx: &mut Context<Self>) {
        let (min, max) = self.host.limits.inspector_width;
        self.prefs.inspector_width = width.clamp(min.into(), max.into()) as u32;
        if commit {
            self.persist();
        }
        cx.notify();
    }

    /// Sets the console drawer height (logical pixels, clamped). Persists when `commit`.
    pub(super) fn set_drawer_height(&mut self, height: i64, commit: bool, cx: &mut Context<Self>) {
        let (min, max) = self.host.limits.console_drawer_height;
        self.prefs.console_drawer_height = height.clamp(min.into(), max.into()) as u32;
        if commit {
            self.persist();
        }
        cx.notify();
    }

    /// The inspector width or drawer height as drawn in the last frame, in logical pixels
    /// (the stored preference before the first frame).
    pub(super) fn drawn_size(&self, kind: DragKind) -> u32 {
        let stored = match kind {
            DragKind::Inspector => self.prefs.inspector_width,
            DragKind::Drawer => self.prefs.console_drawer_height,
        };
        let Some((regions, scale)) = self.drawn else {
            return stored;
        };
        let drawn = match kind {
            DragKind::Inspector => regions.inspector.map(|r| r.w),
            DragKind::Drawer => Some(regions.console.h),
        };
        drawn.map_or(stored, |px| (px / scale).round() as u32)
    }

    pub(super) fn persist(&self) {
        (self.host.persist)(self.prefs);
    }
}
