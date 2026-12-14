//! The toast queue: which toasts are visible, which wait, and when each one expires.
//!
//! Pure state with explicit `Instant` inputs; the model never reads the clock, so it is tested
//! without a window and without sleeping. The gpui host schedules one timer at
//! [`ToastQueue::next_deadline`] and calls [`ToastQueue::expire`] when it fires; with no live,
//! unpaused toast there is no deadline and so no timer.
//!
//! - **Timing** comes from one table, [`DEFAULT_DURATIONS`]: Info and Success 5 s, Warning 8 s,
//!   Error sticky. A toast with an action stays at least [`ACTION_MIN_DURATION`].
//! - **Pausing.** Hover and keyboard focus pause a toast independently ([`PauseReasons`]); it
//!   resumes only when both clear, with the time it had left.
//! - **Overflow.** At most [`DEFAULT_MAX_VISIBLE`] toasts are visible. The rest wait in a FIFO
//!   queue without a timer and get their full duration when they become visible. The queue is
//!   capped at [`MAX_QUEUED`].
//! - **Untrusted text.** Titles, bodies and action labels are flattened through
//!   [`crate::text::one_line`] when the spec is built.

use std::borrow::Cow;
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::{Duration, Instant};

use crate::overlay::MAX_TITLE_CHARS;
use crate::text::{debug_assert_path_free, one_line, sanitize};

/// The label of a toast action whose label has nothing printable.
pub const DEFAULT_ACTION_LABEL: &str = "Open";

/// How many toasts are visible at once unless [`ToastQueue::new`] is given another bound.
pub const DEFAULT_MAX_VISIBLE: usize = 3;

/// How many toasts may wait behind the visible ones.
pub const MAX_QUEUED: usize = 32;

/// The longest body kept, in characters.
pub const MAX_BODY_CHARS: usize = 400;

/// The longest action label kept, in characters.
pub const MAX_ACTION_LABEL_CHARS: usize = 40;

/// The shortest time a toast with an action stays up, so there is time to reach the action.
pub const ACTION_MIN_DURATION: Duration = Duration::from_secs(10);

/// How serious a toast is. Drives the tone, icon and screen-reader role of the view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    /// Neutral information.
    Info,
    /// An action completed.
    Success,
    /// Something needs attention but nothing failed.
    Warning,
    /// Something failed.
    Error,
}

impl Severity {
    /// Every severity.
    pub const ALL: [Severity; 4] = [
        Severity::Info,
        Severity::Success,
        Severity::Warning,
        Severity::Error,
    ];

    /// How long a toast of this severity stays up by default; `None` is sticky.
    pub fn default_duration(self) -> Option<Duration> {
        DEFAULT_DURATIONS
            .iter()
            .find(|(severity, _)| *severity == self)
            .and_then(|(_, duration)| *duration)
    }
}

/// How long a toast of each severity stays up by default; `None` stays until dismissed.
pub const DEFAULT_DURATIONS: [(Severity, Option<Duration>); 4] = [
    (Severity::Info, Some(Duration::from_secs(5))),
    (Severity::Success, Some(Duration::from_secs(5))),
    (Severity::Warning, Some(Duration::from_secs(8))),
    (Severity::Error, None),
];

/// The identifier of one toast, unique within a [`ToastQueue`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ToastId(pub u64);

/// Why a toast left its window's queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastCloseReason {
    /// Its display time ran out.
    Expired,
    /// The user pressed its dismiss button or code removed it.
    Dismissed,
    /// The user invoked its action.
    Action,
    /// Queue capacity was reached while this toast was waiting.
    Evicted,
}

/// The one button a toast may carry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToastAction {
    /// What the caller matches on when the action is activated. Fixed by the caller, not shown.
    pub id: Cow<'static, str>,
    /// The visible label, flattened to one line.
    pub label: String,
}

/// What to show in a toast. Build with [`ToastSpec::info`] and its siblings, then refine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToastSpec {
    /// How serious the toast is.
    pub severity: Severity,
    /// The headline, flattened to one line.
    pub title: String,
    /// Optional detail, flattened to one line.
    pub body: Option<String>,
    /// How long the toast stays up; `None` is sticky. See [`ToastSpec::effective_duration`].
    pub duration: Option<Duration>,
    /// The optional button.
    pub action: Option<ToastAction>,
}

impl ToastSpec {
    /// A toast of `severity` with the default duration for it.
    pub fn new(severity: Severity, title: impl Into<Cow<'static, str>>) -> Self {
        let title = title.into();
        debug_assert_path_free(&title);
        Self {
            severity,
            title: one_line(&title, MAX_TITLE_CHARS),
            body: None,
            duration: severity.default_duration(),
            action: None,
        }
    }

    /// An [`Severity::Info`] toast.
    pub fn info(title: impl Into<Cow<'static, str>>) -> Self {
        Self::new(Severity::Info, title)
    }

    /// A [`Severity::Success`] toast.
    pub fn success(title: impl Into<Cow<'static, str>>) -> Self {
        Self::new(Severity::Success, title)
    }

    /// A [`Severity::Warning`] toast.
    pub fn warning(title: impl Into<Cow<'static, str>>) -> Self {
        Self::new(Severity::Warning, title)
    }

    /// A [`Severity::Error`] toast. Sticky by default.
    pub fn error(title: impl Into<Cow<'static, str>>) -> Self {
        Self::new(Severity::Error, title)
    }

    /// The spec with every text field flattened again, so a field set directly (they are public)
    /// still reaches the screen sanitized. Flattening is idempotent.
    pub(crate) fn sanitized(mut self) -> Self {
        debug_assert_path_free(&self.title);
        self.title = one_line(&self.title, MAX_TITLE_CHARS);
        self.body = self
            .body
            .map(|body| {
                debug_assert_path_free(&body);
                one_line(&body, MAX_BODY_CHARS)
            })
            .filter(|body| !body.is_empty());
        if let Some(action) = self.action.as_mut() {
            debug_assert_path_free(&action.label);
            action.label = sanitize(&action.label, MAX_ACTION_LABEL_CHARS, DEFAULT_ACTION_LABEL);
        }
        self
    }

    /// Adds a detail line. Text that is empty once flattened is dropped.
    #[must_use]
    pub fn body(mut self, body: impl Into<Cow<'static, str>>) -> Self {
        let body = body.into();
        debug_assert_path_free(&body);
        let flat = one_line(&body, MAX_BODY_CHARS);
        self.body = (!flat.is_empty()).then_some(flat);
        self
    }

    /// Replaces the default duration.
    #[must_use]
    pub fn duration(mut self, duration: Duration) -> Self {
        self.duration = Some(duration);
        self
    }

    /// Keeps the toast until it is dismissed.
    #[must_use]
    pub fn sticky(mut self) -> Self {
        self.duration = None;
        self
    }

    /// Adds a button. `id` is what the caller matches on; `label` is shown.
    #[must_use]
    pub fn action(
        mut self,
        id: impl Into<Cow<'static, str>>,
        label: impl Into<Cow<'static, str>>,
    ) -> Self {
        let label = label.into();
        debug_assert_path_free(&label);
        self.action = Some(ToastAction {
            id: id.into(),
            label: sanitize(&label, MAX_ACTION_LABEL_CHARS, DEFAULT_ACTION_LABEL),
        });
        self
    }

    /// The time the toast stays up once visible: the duration, raised to
    /// `ACTION_MIN_DURATION` when there is an action. `None` is sticky.
    pub fn effective_duration(&self) -> Option<Duration> {
        self.duration.map(|duration| {
            if self.action.is_some() {
                duration.max(ACTION_MIN_DURATION)
            } else {
                duration
            }
        })
    }
}

/// Why a visible toast's timer is stopped. Each reason is independent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PauseReasons {
    /// The pointer is over the toast.
    pub hover: bool,
    /// Keyboard or gamepad focus is inside the toast.
    pub focus: bool,
}

impl PauseReasons {
    /// Whether any reason holds.
    pub const fn any(self) -> bool {
        self.hover || self.focus
    }
}

/// Where a toast is in its life.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Timer {
    /// Visible and stays until dismissed.
    Sticky,
    /// Visible and expires at `deadline`.
    Running {
        /// When the toast expires.
        deadline: Instant,
    },
    /// Visible with the timer stopped; `remaining` is what was left.
    Paused {
        /// The time left when the timer stopped.
        remaining: Duration,
    },
    /// Waiting for room; it has no deadline and starts its full duration when promoted.
    Queued,
}

/// One toast and its timer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToastEntry {
    /// The toast's identifier.
    pub id: ToastId,
    /// What it shows.
    pub spec: ToastSpec,
    /// Where it is in its life.
    pub timer: Timer,
    /// Why its timer is stopped, if it is.
    pub paused: PauseReasons,
}

impl ToastEntry {
    fn queued(id: ToastId, spec: ToastSpec) -> Self {
        Self {
            id,
            spec,
            timer: Timer::Queued,
            paused: PauseReasons::default(),
        }
    }

    /// Starts the full duration at `now`, as when a toast becomes visible.
    fn start(&mut self, now: Instant) {
        self.timer = match self.spec.effective_duration() {
            None => Timer::Sticky,
            Some(duration) if self.paused.any() => Timer::Paused {
                remaining: duration,
            },
            // A duration too large for the clock never expires.
            Some(duration) => match now.checked_add(duration) {
                Some(deadline) => Timer::Running { deadline },
                None => Timer::Sticky,
            },
        };
    }

    /// Stops or restarts the timer to match [`ToastEntry::paused`].
    fn sync_pause(&mut self, now: Instant) {
        self.timer = match (self.timer, self.paused.any()) {
            (Timer::Running { deadline }, true) => Timer::Paused {
                remaining: deadline.saturating_duration_since(now),
            },
            (Timer::Paused { remaining }, false) => match now.checked_add(remaining) {
                Some(deadline) => Timer::Running { deadline },
                None => Timer::Sticky,
            },
            (timer, _) => timer,
        };
    }
}

/// The visible toasts, the queue behind them, and every timer.
#[derive(Debug, Clone)]
pub struct ToastQueue {
    max_visible: usize,
    next: u64,
    visible: Rc<Vec<ToastEntry>>,
    queued: VecDeque<ToastEntry>,
}

impl Default for ToastQueue {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_VISIBLE)
    }
}

impl ToastQueue {
    /// An empty queue showing at most `max_visible` toasts (at least one).
    pub fn new(max_visible: usize) -> Self {
        Self {
            max_visible: max_visible.max(1),
            next: 0,
            visible: Rc::new(Vec::new()),
            queued: VecDeque::new(),
        }
    }

    pub(crate) fn configure_limit(&mut self, max: usize) {
        if self.next == 0 {
            self.max_visible = max.max(1);
        }
    }

    /// Adds a toast at `now`. It is visible at once when there is room and queued otherwise.
    ///
    /// When `MAX_QUEUED` toasts already wait, the oldest queued toast that is not sticky is
    /// dropped to make room; if every queued toast is sticky, the oldest of them is.
    pub fn push(&mut self, spec: ToastSpec, now: Instant) -> ToastId {
        self.push_tracked(spec, now).0
    }

    pub(crate) fn push_tracked(
        &mut self,
        spec: ToastSpec,
        now: Instant,
    ) -> (ToastId, Option<ToastId>) {
        let id = ToastId(self.next);
        self.next += 1;
        // The victim is chosen among the toasts already waiting, never the new one.
        let evicted = if self.queued.len() >= MAX_QUEUED {
            let victim = self
                .queued
                .iter()
                .position(|entry| entry.spec.effective_duration().is_some())
                .unwrap_or(0);
            self.queued.remove(victim).map(|entry| entry.id)
        } else {
            None
        };
        self.queued.push_back(ToastEntry::queued(id, spec));
        self.promote(now);
        (id, evicted)
    }

    /// Removes a toast, visible or queued. Returns whether it existed. A freed visible slot is
    /// filled from the queue, and the promoted toast gets its full duration from `now`.
    pub fn dismiss(&mut self, id: ToastId, now: Instant) -> bool {
        if let Some(index) = self.visible.iter().position(|entry| entry.id == id) {
            Rc::make_mut(&mut self.visible).remove(index);
            self.promote(now);
            return true;
        }
        match self.queued.iter().position(|entry| entry.id == id) {
            Some(index) => {
                self.queued.remove(index);
                true
            }
            None => false,
        }
    }

    /// Records whether the pointer is over a visible toast, pausing or resuming its timer.
    /// Unknown and queued ids are ignored.
    pub fn set_hover(&mut self, id: ToastId, hovered: bool, now: Instant) {
        if let Some(entry) = Rc::make_mut(&mut self.visible)
            .iter_mut()
            .find(|entry| entry.id == id)
        {
            entry.paused.hover = hovered;
            entry.sync_pause(now);
        }
    }

    /// Records which visible toast holds focus (`None` for none), pausing it and resuming the one
    /// that lost it. Focus is on at most one toast, and an unknown id counts as none.
    pub fn set_focus(&mut self, focused: Option<ToastId>, now: Instant) {
        for entry in Rc::make_mut(&mut self.visible) {
            entry.paused.focus = Some(entry.id) == focused;
            entry.sync_pause(now);
        }
    }

    /// Removes every visible toast whose deadline is at or before `now` and returns their ids,
    /// oldest first. Freed slots are filled from the queue with full durations from `now`.
    pub fn expire(&mut self, now: Instant) -> Vec<ToastId> {
        let mut expired = Vec::new();
        Rc::make_mut(&mut self.visible).retain(|entry| match entry.timer {
            Timer::Running { deadline } if deadline <= now => {
                expired.push(entry.id);
                false
            }
            _ => true,
        });
        if !expired.is_empty() {
            self.promote(now);
        }
        expired
    }

    /// The soonest deadline among running toasts, or `None` when no timer is needed.
    pub fn next_deadline(&self) -> Option<Instant> {
        self.visible
            .iter()
            .filter_map(|entry| match entry.timer {
                Timer::Running { deadline } => Some(deadline),
                _ => None,
            })
            .min()
    }

    /// The visible toasts, oldest first.
    pub fn visible(&self) -> &[ToastEntry] {
        &self.visible
    }

    pub(crate) fn snapshot(&self) -> Rc<Vec<ToastEntry>> {
        self.visible.clone()
    }

    /// Whether the toast `id` is visible or queued.
    pub fn contains(&self, id: ToastId) -> bool {
        self.visible
            .iter()
            .chain(&self.queued)
            .any(|entry| entry.id == id)
    }

    #[cfg(test)]
    /// How many toasts wait behind the visible ones.
    pub fn queued_len(&self) -> usize {
        self.queued.len()
    }

    /// Moves queued toasts into free visible slots, starting each one's full duration at `now`.
    fn promote(&mut self, now: Instant) {
        while self.visible.len() < self.max_visible {
            let Some(mut entry) = self.queued.pop_front() else {
                break;
            };
            entry.start(now);
            Rc::make_mut(&mut self.visible).push(entry);
        }
    }
}
