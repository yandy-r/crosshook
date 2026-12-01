//! [`Gamepad`]: the gpui entity that turns the bridge reader's [`PadEvent`]s into
//! [`GamepadIntent`]s.
//!
//! The entity owns the receiver task, the repeat schedule and the pure [`PadState`]. It knows
//! nothing about routes, zones or overlays: a subscriber (the shell) decides what a `Move` or
//! a `Back` means. Subscribe with `subscribe_in` and keep both the entity and the
//! subscription. The reader itself lives in `crate::bridge::gamepad`, the only place
//! blocking I/O runs.
//!
//! # Lifecycle
//!
//! - [`Gamepad::start`] starts the bridge reader; [`Gamepad::from_receiver`] takes any
//!   channel, which is how tests inject input without a device.
//! - Directions (D-pad buttons and the left stick) repeat: one move at once, then 400 ms
//!   later and every 120 ms, each on a one-shot timer that exists only while a direction is
//!   held. Every timer carries the generation of the schedule it belongs to, so a wake from a
//!   cancelled or replaced schedule does nothing. Time is `background_executor().now()`, the
//!   fake clock in tests.
//! - Every other button is a press edge: it emits once and holds no state.
//! - A window that is not active rejects input, and losing the window clears the hold and the
//!   schedule ([`Gamepad::track_window_activation`]). A disconnect of the tracked device and
//!   an unavailable reader do the same.
//! - Dropping the entity cancels its tasks, which closes the channel; the reader exits on
//!   its next send. Nothing waits for it.

mod state;

#[cfg(test)]
mod gpui_tests;
#[cfg(test)]
mod tests;

pub use crate::bridge::gamepad::{GamepadDeviceId, PadAxis, PadControl, PadEvent};
pub use state::{PadState, Transition, ACTIVATE, HYSTERESIS, INITIAL_REPEAT, RELEASE, REPEAT};

use std::time::Instant;

use crosshook_widgets::focus::Dir;
use gpui::{App, AppContext, Context, Entity, EventEmitter, Subscription, Task, Window};
use tokio::sync::mpsc;

use crate::bridge::gamepad::SpawnError;

/// What the user asked for with the controller.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GamepadIntent {
    /// One spatial step, repeated while a direction is held.
    Move(Dir),
    /// A.
    Confirm,
    /// B.
    Back,
    /// Y.
    ContextMenu,
    /// LB.
    ZonePrevious,
    /// RB.
    ZoneNext,
    /// LT.
    RoutePrevious,
    /// RT.
    RouteNext,
}

impl PadControl {
    /// The spatial direction of a D-pad button; `None` for every other control.
    pub fn direction(self) -> Option<Dir> {
        match self {
            Self::DPadUp => Some(Dir::Up),
            Self::DPadDown => Some(Dir::Down),
            Self::DPadLeft => Some(Dir::Left),
            Self::DPadRight => Some(Dir::Right),
            Self::South
            | Self::East
            | Self::North
            | Self::LeftTrigger
            | Self::RightTrigger
            | Self::LeftTrigger2
            | Self::RightTrigger2 => None,
        }
    }

    /// The intent of a non-direction button, emitted on its press edge only.
    pub fn intent(self) -> Option<GamepadIntent> {
        match self {
            Self::South => Some(GamepadIntent::Confirm),
            Self::East => Some(GamepadIntent::Back),
            Self::North => Some(GamepadIntent::ContextMenu),
            Self::LeftTrigger => Some(GamepadIntent::ZonePrevious),
            Self::RightTrigger => Some(GamepadIntent::ZoneNext),
            Self::LeftTrigger2 => Some(GamepadIntent::RoutePrevious),
            Self::RightTrigger2 => Some(GamepadIntent::RouteNext),
            Self::DPadUp | Self::DPadDown | Self::DPadLeft | Self::DPadRight => None,
        }
    }
}

/// An armed one-shot repeat timer and the schedule it belongs to.
struct Repeat {
    generation: u64,
    /// Held only so the timer is cancelled when the schedule is replaced or dropped.
    _timer: Task<()>,
}

/// The controller input source: drains the bridge reader and emits [`GamepadIntent`]s.
pub struct Gamepad {
    state: PadState,
    /// Whether the window is active. Input is rejected while it is not, and losing it clears
    /// the hold.
    window_active: bool,
    /// Drains the reader's channel; held only so it is cancelled with the entity.
    _receiver: Task<()>,
    /// The armed repeat timer; `None` while nothing is held.
    repeat: Option<Repeat>,
    /// Bumped whenever the schedule changes, so a stale timer wake can be told apart.
    generation: u64,
}

impl EventEmitter<GamepadIntent> for Gamepad {}

impl Gamepad {
    /// Starts the bridge reader and returns the entity that turns its events into intents.
    ///
    /// Fails only when the reader thread cannot be spawned. A reader that cannot open the
    /// devices reports `Unavailable` through the channel instead, and the entity simply stays
    /// idle: keyboard navigation is unaffected either way.
    pub fn start(cx: &mut App) -> Result<Entity<Self>, SpawnError> {
        let receiver = crate::bridge::gamepad::start()?;
        Ok(cx.new(|cx| Self::from_receiver(receiver, cx)))
    }

    /// The entity over an existing channel: the seam for synthetic input.
    pub fn from_receiver(mut receiver: mpsc::Receiver<PadEvent>, cx: &mut Context<Self>) -> Self {
        let draining = cx.spawn(async move |this, cx| {
            while let Some(event) = receiver.recv().await {
                if this
                    .update(cx, |gamepad, cx| gamepad.handle(event, cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        Self {
            state: PadState::new(),
            window_active: true,
            _receiver: draining,
            repeat: None,
            generation: 0,
        }
    }

    /// Whether input is accepted right now.
    pub fn window_active(&self) -> bool {
        self.window_active
    }

    /// The direction being held, if any.
    pub fn held(&self) -> Option<Dir> {
        self.state.held()
    }

    /// Whether a repeat timer is armed: exactly while a direction is held.
    pub fn repeating(&self) -> bool {
        self.repeat.is_some()
    }

    /// Records whether the window is active. Losing the window clears the hold and cancels
    /// the schedule; nothing is accepted until it is active again.
    pub fn set_window_active(&mut self, active: bool) {
        self.window_active = active;
        if !active {
            self.clear();
        }
    }

    /// Keeps the entity in step with `window`'s active state, starting now. Call it once per
    /// window and keep the returned subscription.
    pub fn track_window_activation<C: AppContext>(
        entity: &Entity<Self>,
        window: &mut Window,
        cx: &mut C,
    ) -> Subscription {
        cx.update_entity(entity, |gamepad, cx| {
            gamepad.set_window_active(window.is_window_active());
            cx.observe_window_activation(window, |gamepad, window, _| {
                gamepad.set_window_active(window.is_window_active());
            })
        })
    }

    fn handle(&mut self, event: PadEvent, cx: &mut Context<Self>) {
        if !self.window_active {
            return;
        }
        match event {
            // Non-direction buttons are press edges only: no state, no repeat.
            PadEvent::ButtonPressed { button, .. } if button.direction().is_none() => {
                if let Some(intent) = button.intent() {
                    cx.emit(intent);
                }
            }
            _ => {
                let now = cx.background_executor().now();
                let transition = self.state.apply(event, now);
                self.follow(transition, cx);
            }
        }
    }

    /// Applies a reducer transition: emit and (re)arm, or cancel.
    fn follow(&mut self, transition: Transition, cx: &mut Context<Self>) {
        match transition {
            Transition::Unchanged => {}
            Transition::Move {
                direction,
                deadline,
            } => {
                cx.emit(GamepadIntent::Move(direction));
                self.arm(deadline, cx);
            }
            Transition::Released => self.clear(),
        }
    }

    /// Arms a one-shot timer for `deadline` under a fresh generation, replacing (and so
    /// cancelling) any earlier one.
    fn arm(&mut self, deadline: Instant, cx: &mut Context<Self>) {
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        let executor = cx.background_executor().clone();
        let delay = deadline.saturating_duration_since(executor.now());
        let timer = cx.spawn(async move |this, cx| {
            executor.timer(delay).await;
            this.update(cx, |gamepad, cx| gamepad.repeat_fired(generation, cx))
                .ok();
        });
        self.repeat = Some(Repeat {
            generation,
            _timer: timer,
        });
    }

    /// The timer of `generation` woke. The generation comes first: a replaced task can still
    /// be polled once after it was dropped, and a cancelled schedule must not emit.
    fn repeat_fired(&mut self, generation: u64, cx: &mut Context<Self>) {
        if self.repeat.as_ref().map(|repeat| repeat.generation) != Some(generation) {
            return;
        }
        let now = cx.background_executor().now();
        match self.state.repeat(now) {
            // Woke before the deadline: re-arm for the same instant, or drop the timer when
            // nothing is held any more.
            Transition::Unchanged => match self.state.deadline() {
                Some(deadline) => self.arm(deadline, cx),
                None => self.repeat = None,
            },
            transition => self.follow(transition, cx),
        }
    }

    /// Ends any hold and cancels the schedule. The generation bump makes a wake that is
    /// already in flight a no-op.
    fn clear(&mut self) {
        self.state.reset();
        self.repeat = None;
        self.generation = self.generation.wrapping_add(1);
    }
}
