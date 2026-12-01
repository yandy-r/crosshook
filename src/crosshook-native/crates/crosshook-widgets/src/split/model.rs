//! The toolkit-free split arithmetic: limits, the sized pane's size and collapsed flag, and every
//! gesture (step, min, max, toggle, reset, drag) as a pure state change.

/// The bounds of the sized pane, in logical pixels (before UI scale).
///
/// [`SplitModel::new`] normalizes them: `max` is raised to `min`, `default` is clamped into
/// `min..=max`, `collapse_threshold` is lowered to `min` and `step` is raised to 1. A
/// `collapse_threshold` of 0 makes the pane non-collapsible.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SplitLimits {
    /// The smallest expanded size.
    pub min: u32,
    /// The largest size.
    pub max: u32,
    /// The size a double-click (reset) restores and a fresh split starts at.
    pub default: u32,
    /// A drag that would leave the pane narrower than this collapses it; 0 never collapses.
    pub collapse_threshold: u32,
    /// How far one arrow key moves the handle.
    pub step: u32,
}

impl SplitLimits {
    /// The limits with every invariant enforced (see the type docs).
    #[must_use]
    pub fn normalized(self) -> Self {
        let max = self.max.max(self.min);
        Self {
            min: self.min,
            max,
            default: self.default.clamp(self.min, max),
            collapse_threshold: self.collapse_threshold.min(self.min),
            step: self.step.max(1),
        }
    }

    /// Whether the pane can collapse at all.
    pub fn collapsible(&self) -> bool {
        self.collapse_threshold > 0
    }
}

/// One change to the split, reported to the host.
///
/// `committed` is `false` for every live update during a pointer drag and `true` once the drag
/// ends and for each keyboard, double-click or screen-reader gesture. Persist only committed
/// changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SplitChange {
    /// The sized pane's remembered size, kept while it is collapsed.
    pub size: u32,
    pub collapsed: bool,
    pub committed: bool,
}

/// The split's state: its limits, the sized pane's size, whether it is collapsed, and the room
/// its container leaves for the sized pane.
///
/// The size is always within `min..=max`. Collapsing keeps it, so expanding again returns to
/// the last size; only [`SplitModel::drawn_size`] drops to 0.
///
/// # Room
///
/// The room (set by the view every frame it is measured, never persisted) is how much of the
/// container is left for the sized pane once the handle is drawn. A stored size larger than the
/// room is kept, so a restored size comes back when the window grows again, but it is drawn
/// clamped to the room ([`SplitModel::drawn_size`]). Every gesture that sets a size (arrows,
/// End, reset, drag) clamps it to [`SplitModel::effective_max`], so a reported size always fits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SplitModel {
    limits: SplitLimits,
    size: u32,
    collapsed: bool,
    /// Logical pixels the container leaves for the sized pane; `None` until measured.
    room: Option<u32>,
}

impl SplitModel {
    /// A split at its default size, expanded.
    pub fn new(limits: SplitLimits) -> Self {
        let limits = limits.normalized();
        Self {
            limits,
            size: limits.default,
            collapsed: false,
            room: None,
        }
    }

    /// A split restored from saved preferences: `size` is clamped into the limits (`None` means
    /// the default) and `collapsed` is ignored for a non-collapsible pane.
    pub fn restore(limits: SplitLimits, size: Option<u32>, collapsed: bool) -> Self {
        let limits = limits.normalized();
        Self {
            limits,
            size: size.map_or(limits.default, |size| size.clamp(limits.min, limits.max)),
            collapsed: collapsed && limits.collapsible(),
            room: None,
        }
    }

    pub fn limits(&self) -> SplitLimits {
        self.limits
    }

    /// The sized pane's size, remembered while it is collapsed.
    pub fn size(&self) -> u32 {
        self.size
    }

    pub fn collapsed(&self) -> bool {
        self.collapsed
    }

    /// The size the pane is drawn at: 0 while collapsed, and never more than the room (even below
    /// `min` when the container is that small, so the handle stays on screen).
    pub fn drawn_size(&self) -> u32 {
        if self.collapsed {
            0
        } else {
            self.room.map_or(self.size, |room| self.size.min(room))
        }
    }

    /// The room the container leaves for the sized pane, in logical pixels (`None` until
    /// measured). Runtime-only.
    pub fn room(&self) -> Option<u32> {
        self.room
    }

    /// Sets the room the container leaves for the sized pane (see the type docs). The stored size
    /// is kept. Returns whether the room changed.
    pub fn set_room(&mut self, room: Option<u32>) -> bool {
        let changed = self.room != room;
        self.room = room;
        changed
    }

    /// The largest size a gesture may set: `max`, lowered to the room when the container is
    /// smaller, but never below `min`.
    pub fn effective_max(&self) -> u32 {
        self.room.map_or(self.limits.max, |room| {
            room.clamp(self.limits.min, self.limits.max)
        })
    }

    /// The bounds a gesture clamps a size to: `min..=effective_max`.
    fn bounds(&self) -> (u32, u32) {
        (self.limits.min, self.effective_max())
    }

    fn change(&self, committed: bool) -> SplitChange {
        SplitChange {
            size: self.size,
            collapsed: self.collapsed,
            committed,
        }
    }

    /// One arrow-key step: `direction > 0` grows the sized pane by `step`, `direction < 0`
    /// shrinks it, clamped to `min..=`[`effective_max`](Self::effective_max). Growing a collapsed pane expands it to its remembered
    /// size first; shrinking a collapsed pane leaves it collapsed. Committed.
    pub fn step(&mut self, direction: i32) -> SplitChange {
        if self.collapsed {
            if direction > 0 {
                self.collapsed = false;
            }
            return self.change(true);
        }
        let delta = i64::from(self.limits.step) * i64::from(direction.signum());
        // From the size as drawn, so a stored size larger than the room moves visibly.
        let from = self.size.min(self.effective_max());
        if delta > 0 && from >= self.effective_max() {
            // Already as large as fits: keep a stored size larger than the room.
            return self.change(true);
        }
        self.size = clamp_size(i64::from(from) + delta, self.bounds());
        self.change(true)
    }

    /// Home: the minimum size, expanded. Committed.
    pub fn set_to_min(&mut self) -> SplitChange {
        self.size = self.limits.min;
        self.collapsed = false;
        self.change(true)
    }

    /// End: the [effective maximum](Self::effective_max), expanded. Committed.
    pub fn set_to_max(&mut self) -> SplitChange {
        self.size = self.effective_max();
        self.collapsed = false;
        self.change(true)
    }

    /// Enter: collapses or expands the pane, keeping its size. A no-op for a non-collapsible
    /// pane. Committed.
    pub fn toggle_collapse(&mut self) -> SplitChange {
        if self.limits.collapsible() {
            self.collapsed = !self.collapsed;
        }
        self.change(true)
    }

    /// The screen reader's collapse: collapses a collapsible pane, keeping its size. Committed.
    pub fn collapse(&mut self) -> SplitChange {
        self.collapsed = self.limits.collapsible();
        self.change(true)
    }

    /// The screen reader's expand: expands the pane to its remembered size. Committed.
    pub fn expand(&mut self) -> SplitChange {
        self.collapsed = false;
        self.change(true)
    }

    /// Double-click: the default size (lowered to the
    /// [effective maximum](Self::effective_max)), expanded. Committed.
    pub fn reset(&mut self) -> SplitChange {
        self.size = self.limits.default.min(self.effective_max());
        self.collapsed = false;
        self.change(true)
    }

    /// A live drag update: the pane is `start` (its drawn size when the drag began) grown by
    /// `delta_px` logical pixels. A result below the collapse threshold collapses the pane and
    /// keeps its last size; anything else expands it, clamped to
    /// `min..=`[`effective_max`](Self::effective_max). Not committed.
    pub fn drag_to(&mut self, delta_px: f32, start: u32) -> SplitChange {
        let target = f64::from(start) + f64::from(delta_px);
        if !target.is_finite() {
            return self.change(false);
        }
        if self.limits.collapsible() && target < f64::from(self.limits.collapse_threshold) {
            self.collapsed = true;
        } else {
            self.collapsed = false;
            // `target` is finite; the cast saturates and the clamp bounds it. A move that leaves
            // the drawn size as it is keeps the stored size, which may be larger than the room.
            let size = clamp_size(target.round() as i64, self.bounds());
            if size != self.size.min(self.effective_max()) {
                self.size = size;
            }
        }
        self.change(false)
    }
}

/// `value` clamped to `min..=max` (`min <= max`).
fn clamp_size(value: i64, (min, max): (u32, u32)) -> u32 {
    let clamped = value.clamp(i64::from(min), i64::from(max));
    u32::try_from(clamped).unwrap_or(max)
}

#[cfg(test)]
#[path = "model_tests.rs"]
mod tests;
