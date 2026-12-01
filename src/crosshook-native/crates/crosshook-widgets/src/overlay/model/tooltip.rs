//! The tooltip model: when a tooltip is requested, when it is due and which target shows it.
//!
//! The model is pure. Every method takes the current time as an explicit `Instant`, so tests need
//! no clock and no window, and the model never reads `Instant::now()`. The host schedules one
//! timer for [`TooltipModel::due`] on gpui's executor clock, calls [`TooltipModel::fire`] when it
//! elapses, and drops the timer when the request is cancelled; nothing ticks while idle.
//!
//! At most one tooltip is pending and at most one is shown. A new request replaces the pending
//! one. The controller-mode rule (no tooltips while a gamepad drives focus) is the caller's: it
//! passes `suppressed = true` to [`TooltipModel::request`], which then does nothing.

use std::time::{Duration, Instant};

use crate::focus::FocusId;

/// How long the pointer must rest on a target before its tooltip shows.
pub const TOOLTIP_DELAY: Duration = Duration::from_millis(500);

/// How long keyboard focus must rest on a target before its tooltip shows. Shorter than
/// [`TOOLTIP_DELAY`] because a focused target is a deliberate choice, not a pass-over.
pub const TOOLTIP_FOCUS_DELAY: Duration = Duration::from_millis(300);

/// What asked for a tooltip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TooltipTrigger {
    /// The pointer entered the target.
    Pointer,
    /// The target received keyboard focus.
    Focus,
}

impl TooltipTrigger {
    /// The delay between a request from this trigger and its tooltip showing.
    pub const fn delay(self) -> Duration {
        match self {
            Self::Pointer => TOOLTIP_DELAY,
            Self::Focus => TOOLTIP_FOCUS_DELAY,
        }
    }
}

/// A request waiting for its delay to elapse.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Pending {
    key: FocusId,
    trigger: TooltipTrigger,
    due: Instant,
}

/// The pending and shown tooltip of one window.
#[derive(Debug, Clone, Default)]
pub struct TooltipModel {
    pending: Option<Pending>,
    /// The target showing and the trigger that showed it.
    shown: Option<(FocusId, TooltipTrigger)>,
}

impl TooltipModel {
    /// An empty model: nothing pending, nothing shown.
    pub fn new() -> Self {
        Self::default()
    }

    /// Asks for the tooltip of `key`, due `trigger.delay()` after `now`. Replaces any pending
    /// request. Does nothing when `suppressed`, and leaves the shown tooltip alone.
    pub fn request(
        &mut self,
        key: FocusId,
        trigger: TooltipTrigger,
        now: Instant,
        suppressed: bool,
    ) {
        if suppressed {
            return;
        }
        self.pending = Some(Pending {
            due: now + trigger.delay(),
            key,
            trigger,
        });
    }

    /// Withdraws the pending request when it is for `key` from `trigger`. A different key or
    /// trigger leaves the pending request alone, so a stale leave never cancels a newer enter.
    pub fn cancel(&mut self, key: &FocusId, trigger: TooltipTrigger) {
        if self
            .pending
            .as_ref()
            .is_some_and(|pending| pending.key == *key && pending.trigger == trigger)
        {
            self.pending = None;
        }
    }

    /// When the pending request is due, or `None` with nothing pending. The host arms one timer
    /// for this instant.
    pub fn due(&self) -> Option<Instant> {
        self.pending.as_ref().map(|pending| pending.due)
    }

    /// Shows the pending tooltip once `now` has reached its due time and returns its target.
    /// Before that, or with nothing pending, returns `None` and changes nothing.
    pub fn fire(&mut self, now: Instant) -> Option<&FocusId> {
        if self
            .pending
            .as_ref()
            .is_none_or(|pending| now < pending.due)
        {
            return None;
        }
        self.shown = self
            .pending
            .take()
            .map(|pending| (pending.key, pending.trigger));
        self.shown()
    }

    /// The target whose tooltip is showing.
    pub fn shown(&self) -> Option<&FocusId> {
        self.shown.as_ref().map(|(key, _)| key)
    }

    /// Whether the tooltip of `key` is showing because of `trigger`.
    pub fn shown_by(&self, key: &FocusId, trigger: TooltipTrigger) -> bool {
        self.shown
            .as_ref()
            .is_some_and(|(shown, by)| shown == key && *by == trigger)
    }

    /// Hides the shown tooltip and keeps any pending request.
    pub fn hide_shown(&mut self) {
        self.shown = None;
    }

    /// Hides the shown tooltip and drops any pending request.
    pub fn hide(&mut self) {
        self.pending = None;
        self.shown = None;
    }
}
