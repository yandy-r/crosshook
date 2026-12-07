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
//! - Dropping the entity cancels its tasks and closes the reader's control socket, waking
//!   its blocking wait so it exits. Nothing waits for it.

mod dedupe;
mod state;

#[cfg(test)]
mod gpui_tests;
#[cfg(test)]
mod tests;

pub use crate::bridge::gamepad::{GamepadDeviceId, PadAxis, PadControl, PadEvent};
pub use state::{PadState, Transition, ACTIVATE, HYSTERESIS, INITIAL_REPEAT, RELEASE, REPEAT};

use std::collections::HashMap;
use std::time::Instant;

use crosshook_view_model::navigation::controller::{ControllerLegend, LegendIntent, PadLayout};
use crosshook_view_model::ViewModel as _;
use crosshook_widgets::focus::Dir;
use gpui::{App, AppContext, Context, Entity, EventEmitter, Subscription, Task, Window};
use tokio::sync::mpsc;

use crate::bridge::gamepad::{ReaderControl, SpawnError, TimedEvent};
use dedupe::Dedupe;

struct AutoEngaged;
impl gpui::Global for AutoEngaged {}

/// The first accepted controller action latches auto mode for this UI session.
pub(crate) fn engage_auto(cx: &mut App) {
    if !auto_engaged(cx) {
        cx.set_global(AutoEngaged);
    }
}

pub(crate) fn auto_engaged(cx: &App) -> bool {
    cx.has_global::<AutoEngaged>()
}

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
    /// Direction state of virtual candidates, retained for a virtual-first mirror.
    /// These candidates never arm repeat timers until they own navigation.
    virtual_directions: HashMap<GamepadDeviceId, PadState>,
    dedupe: Dedupe,
    legend: ControllerLegend,
    controller: Option<ReaderControl>,
    enabled: bool,
    /// Whether the window is active. Input is rejected while it is not, and losing it clears
    /// the hold.
    window_active: bool,
    /// Drains the reader's channel; held only so it is cancelled with the entity.
    _receiver: Task<()>,
    resume: Option<Task<()>>,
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
        let (receiver, controller) = crate::bridge::gamepad::start()?;
        Ok(cx.new(|cx| Self::receive(receiver, Some(controller), |frame, _| frame, cx)))
    }

    /// The entity over an existing channel: the seam for synthetic input.
    pub fn from_receiver(receiver: mpsc::Receiver<PadEvent>, cx: &mut Context<Self>) -> Self {
        Self::receive(receiver, None, |event, at| TimedEvent { event, at }, cx)
    }

    fn receive<T: Send + 'static>(
        mut receiver: mpsc::Receiver<T>,
        controller: Option<ReaderControl>,
        frame: fn(T, Instant) -> TimedEvent,
        cx: &mut Context<Self>,
    ) -> Self {
        let draining = cx.spawn(async move |this, cx| {
            while let Some(event) = receiver.recv().await {
                if this
                    .update(cx, |gamepad, cx| {
                        let now = cx.background_executor().now();
                        gamepad.handle(frame(event, now), now, cx);
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        let resume = controller
            .clone()
            .map(|controller| cx.spawn(async move |_, _| controller.watch_resume().await));
        Self {
            state: PadState::new(),
            virtual_directions: HashMap::new(),
            dedupe: Dedupe::default(),
            legend: ControllerLegend::default(),
            controller,
            enabled: true,
            window_active: true,
            _receiver: draining,
            resume,
            repeat: None,
            generation: 0,
        }
    }

    pub(crate) fn layout(&self, fallback: PadLayout) -> PadLayout {
        self.legend.layout(fallback)
    }

    pub(crate) fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.reset_activity();
            self.publish_inventory();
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
            self.reset_activity();
            self.publish_inventory();
        } else if let Some(controller) = &self.controller {
            controller.rescan();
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
            cx.observe_window_activation(window, |gamepad, window, cx| {
                gamepad.set_window_active(window.is_window_active());
                cx.notify();
            })
        })
    }

    fn handle(&mut self, frame: TimedEvent, now: Instant, cx: &mut Context<Self>) {
        let active_before = self.dedupe.active();
        let device = match frame.event {
            PadEvent::Devices(devices) => {
                self.dedupe.inventory(devices);
                self.virtual_directions
                    .retain(|id, _| self.dedupe.is_virtual(*id));
                self.topology_changed(active_before, cx);
                return;
            }
            PadEvent::Disconnected { device } => {
                self.dedupe.disconnect(device);
                self.virtual_directions.remove(&device);
                self.topology_changed(active_before, cx);
                return;
            }
            PadEvent::Resumed => {
                self.reset_activity();
                self.topology_changed(active_before, cx);
                return;
            }
            PadEvent::Unavailable => {
                self.dedupe.inventory(Vec::new());
                self.reset_activity();
                self.topology_changed(active_before, cx);
                self.resume = None;
                self.controller = None;
                return;
            }
            PadEvent::ButtonPressed { device, .. }
            | PadEvent::ButtonReleased { device, .. }
            | PadEvent::AxisChanged { device, .. } => device,
        };
        if !self.window_active || !self.enabled {
            return;
        }
        let virtual_candidate = active_before != Some(device) && self.dedupe.is_virtual(device);
        let mut next = if active_before == Some(device) {
            self.state
        } else {
            self.virtual_directions
                .get(&device)
                .copied()
                .unwrap_or_default()
        };
        let button = match frame.event {
            PadEvent::ButtonPressed { button, .. } => Some(button),
            _ => None,
        };
        let transition = next.apply(frame.event, now);
        if virtual_candidate {
            self.virtual_directions.insert(device, next);
        }
        let action = match transition {
            Transition::Move { direction, .. } => Some(GamepadIntent::Move(direction)),
            _ => button.and_then(PadControl::intent),
        };
        let device_before = self.dedupe.active_device();
        let decision = self.dedupe.input(
            device,
            action,
            button.is_some(),
            self.state.held().is_some(),
            frame.at,
        );
        let active = self.dedupe.active();
        let active_changed = active_before != active;
        if active_changed {
            let former = self.state;
            self.clear();
            let candidate = active.and_then(|id| self.virtual_directions.remove(&id));
            if let (false, Some(mut state)) = (decision.track, candidate) {
                let expected = match action {
                    Some(GamepadIntent::Move(direction)) => Some(direction),
                    _ => {
                        state.keep_repeat_cadence(former);
                        former.held()
                    }
                };
                if let Some(deadline) = state.deadline().filter(|_| state.held() == expected) {
                    self.state = state;
                    self.arm(deadline, cx);
                }
            }
        }
        if active_changed || device_before != self.dedupe.active_device() {
            self.refresh_legend();
            cx.notify();
        }
        if decision.track {
            self.state = next;
            match transition {
                Transition::Move { deadline, .. } => self.arm(deadline, cx),
                Transition::Released => self.clear(),
                Transition::Unchanged => {}
            }
        }
        if decision.emit {
            if let Some(action) = action {
                cx.emit(action);
            }
        }
        if button.is_some() || active_changed {
            self.publish_inventory();
        }
    }

    fn topology_changed(&mut self, active_before: Option<GamepadDeviceId>, cx: &mut Context<Self>) {
        if active_before != self.dedupe.active() {
            self.clear();
        }
        self.refresh_legend();
        cx.notify();
        self.publish_inventory();
    }

    fn refresh_legend(&mut self) {
        self.legend.reduce(LegendIntent::ActiveDeviceChanged(
            self.dedupe.active_device(),
        ));
    }

    fn publish_inventory(&self) {
        if self.controller.is_some() {
            crate::bridge::gamepad::record_inventory(self.dedupe.devices().map(|(id, device)| {
                (
                    device,
                    self.dedupe.active() == Some(id),
                    self.dedupe.suppressed(id),
                )
            }));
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

    fn reset_activity(&mut self) {
        self.clear();
        self.virtual_directions.clear();
        self.dedupe.reset_activity();
        self.refresh_legend();
    }

    /// Ends any hold and cancels the schedule. The generation bump makes a wake that is
    /// already in flight a no-op.
    fn clear(&mut self) {
        self.state.reset();
        self.repeat = None;
        self.generation = self.generation.wrapping_add(1);
    }
}
