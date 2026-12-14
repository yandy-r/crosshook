//! Pure direction, hysteresis and repeat state for one tracked gamepad.
//!
//! No I/O and no clock: every time is an explicit [`Instant`], so the whole model is
//! testable with plain `#[test]`s. The state is a fixed size and runtime-only.
//!
//! # Model
//!
//! - **One tracked device.** The last device that produced a direction is tracked: its stick
//!   and D-pad are remembered. Another device's events are ignored unless they *start* a
//!   direction, in which case that device takes over, whatever the tracked device held (it
//!   starts with a neutral stick except for the axis that triggered it). A release or
//!   disconnect from any other device can never cancel a hold. Device arbitration occurs in
//!   the caller.
//! - **Stick hysteresis.** A direction starts when the dominant axis (the larger absolute
//!   value; ties go to the horizontal axis) reaches [`ACTIVATE`]. It is kept while that axis
//!   stays at least [`RELEASE`] in the same sign, so a value between the two thresholds never
//!   re-edges. The other axis takes over a hold only when it is fully engaged and exceeds the
//!   held axis by the hysteresis width ([`HYSTERESIS`]), so a held diagonal never flip-flops.
//!   Below [`RELEASE`] the hold ends, which lets a reversal start the opposite direction from
//!   the same event.
//! - **D-pad.** Pressed buttons are kept in press order: the latest press is the direction,
//!   and when it is released the hold falls back to the previous one. The D-pad has priority
//!   over the stick; when its last button is released, an engaged stick continues the hold.
//! - **Repeat.** A direction (new or changed) is due [`INITIAL_REPEAT`] later and then every
//!   [`REPEAT`]. A late wake moves once and skips the missed slots instead of catching up.
//!   The deadline exists exactly while a direction is held.

use std::time::{Duration, Instant};

use crosshook_widgets::focus::Dir;

use crate::bridge::gamepad::{axis_value, GamepadDeviceId, PadAxis, PadEvent};

/// Stick magnitude at which a direction starts.
pub const ACTIVATE: f32 = 0.50;
/// Stick magnitude below which a held direction ends.
pub const RELEASE: f32 = 0.40;
/// How much the other axis must exceed a held axis by to take over its hold.
pub const HYSTERESIS: f32 = ACTIVATE - RELEASE;
/// How long a held direction waits before its first repeat.
pub const INITIAL_REPEAT: Duration = Duration::from_millis(400);
/// How often a held direction repeats after the first one.
pub const REPEAT: Duration = Duration::from_millis(120);

/// What one input or timer event changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transition {
    /// Nothing to emit; the schedule stays as it was.
    Unchanged,
    /// Emit `Move(direction)` now and (re)start the repeat schedule at `deadline`.
    Move { direction: Dir, deadline: Instant },
    /// The hold ended: cancel the schedule.
    Released,
}

/// The left stick, positive X right and positive Y up. Values are always sanitized.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Stick {
    x: f32,
    y: f32,
}

impl Stick {
    fn with(mut self, axis: PadAxis, value: f32) -> Self {
        self.set(axis, value);
        self
    }

    fn set(&mut self, axis: PadAxis, value: f32) {
        *match axis {
            PadAxis::LeftStickX => &mut self.x,
            PadAxis::LeftStickY => &mut self.y,
        } = axis_value(value);
    }

    /// The axis with the larger absolute value and that magnitude. Ties go to X.
    fn dominant(self) -> (Dir, f32) {
        if self.x.abs() >= self.y.abs() {
            (axis_direction(self.x, true), self.x.abs())
        } else {
            (axis_direction(self.y, false), self.y.abs())
        }
    }

    /// The signed value along `direction`: positive means toward it.
    fn along(self, direction: Dir) -> f32 {
        match direction {
            Dir::Right => self.x,
            Dir::Left => -self.x,
            Dir::Up => self.y,
            Dir::Down => -self.y,
        }
    }
}

/// Which way a signed axis value points; `horizontal` picks the axis.
fn axis_direction(value: f32, horizontal: bool) -> Dir {
    match (horizontal, value >= 0.0) {
        (true, true) => Dir::Right,
        (true, false) => Dir::Left,
        (false, true) => Dir::Up,
        (false, false) => Dir::Down,
    }
}

/// The D-pad buttons held, latest press first. Fixed size: at most the four directions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct DpadHeld {
    order: [Option<Dir>; 4],
}

impl DpadHeld {
    fn press(&mut self, direction: Dir) {
        self.release(direction);
        self.order.rotate_right(1);
        self.order[0] = Some(direction);
    }

    fn release(&mut self, direction: Dir) {
        let mut kept = [None; 4];
        let mut next = 0;
        for slot in self.order {
            if slot.is_some_and(|held| held != direction) {
                kept[next] = slot;
                next += 1;
            }
        }
        self.order = kept;
    }

    fn latest(self) -> Option<Dir> {
        self.order[0]
    }
}

/// What a held direction came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    Dpad,
    Stick,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Hold {
    direction: Dir,
    source: Source,
}

impl Hold {
    fn dpad(direction: Dir) -> Self {
        Self {
            direction,
            source: Source::Dpad,
        }
    }

    fn stick(direction: Dir) -> Self {
        Self {
            direction,
            source: Source::Stick,
        }
    }
}

/// The direction, hysteresis and repeat state of one tracked gamepad.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PadState {
    tracked: Option<GamepadDeviceId>,
    stick: Stick,
    dpad: DpadHeld,
    hold: Option<Hold>,
    deadline: Option<Instant>,
}

impl PadState {
    pub fn new() -> Self {
        Self::default()
    }

    /// The direction being held, if any.
    pub fn held(&self) -> Option<Dir> {
        self.hold.map(|hold| hold.direction)
    }

    /// When the held direction repeats next; `None` while nothing is held.
    pub fn deadline(&self) -> Option<Instant> {
        self.deadline
    }

    /// Keep the former owner's repeat deadline when both devices hold the same direction.
    pub(super) fn keep_repeat_cadence(&mut self, former: Self) {
        if self.held() == former.held() {
            self.deadline = former.deadline;
        }
    }

    #[cfg(test)]
    /// The device whose stick and D-pad are tracked.
    pub fn tracked_device(&self) -> Option<GamepadDeviceId> {
        self.tracked
    }

    /// Applies one reader event observed at `now`.
    pub fn apply(&mut self, event: PadEvent, now: Instant) -> Transition {
        match event {
            PadEvent::ButtonPressed { device, button } => {
                let Some(direction) = button.direction() else {
                    return Transition::Unchanged;
                };
                self.take_over(device, Stick::default());
                self.dpad.press(direction);
                self.engage(Hold::dpad(direction), now)
            }
            PadEvent::ButtonReleased { device, button } => {
                let Some(direction) = button.direction() else {
                    return Transition::Unchanged;
                };
                if self.tracked != Some(device) {
                    return Transition::Unchanged;
                }
                self.dpad.release(direction);
                if self.hold != Some(Hold::dpad(direction)) {
                    return Transition::Unchanged;
                }
                // Fall back to the previous button still held, then to an engaged stick.
                match self.dpad.latest() {
                    Some(previous) => self.engage(Hold::dpad(previous), now),
                    None => match stick_direction(self.stick, None) {
                        Some(direction) => self.engage(Hold::stick(direction), now),
                        None => self.release(),
                    },
                }
            }
            PadEvent::AxisChanged {
                device,
                axis,
                value,
            } => self.stick_changed(device, axis, value, now),
            PadEvent::Disconnected { device } => {
                if self.tracked != Some(device) {
                    return Transition::Unchanged;
                }
                let transition = self.release();
                self.tracked = None;
                transition
            }
            PadEvent::Resumed | PadEvent::Unavailable => self.reset(),
            PadEvent::Devices(_) => Transition::Unchanged,
        }
    }

    /// A left-stick axis of `device` changed. The tracked device's D-pad keeps its hold
    /// meanwhile; a direction from another device takes over whatever was held.
    fn stick_changed(
        &mut self,
        device: GamepadDeviceId,
        axis: PadAxis,
        value: f32,
        now: Instant,
    ) -> Transition {
        if self.tracked != Some(device) {
            // Nothing is known about this device's other axis, so only a direction that
            // starts at once takes over; anything else from it is ignored.
            let candidate = Stick::default().with(axis, value);
            let Some(direction) = stick_direction(candidate, None) else {
                return Transition::Unchanged;
            };
            self.take_over(device, candidate);
            return self.engage(Hold::stick(direction), now);
        }
        self.stick.set(axis, value);
        if self.hold.is_some_and(|hold| hold.source == Source::Dpad) {
            return Transition::Unchanged;
        }
        let current = self.hold.map(|hold| hold.direction);
        match stick_direction(self.stick, current) {
            Some(direction) if Some(direction) == current => Transition::Unchanged,
            Some(direction) => self.engage(Hold::stick(direction), now),
            None => self.release(),
        }
    }

    /// The repeat timer woke at `now`. Emits the held direction when it is due and sets the
    /// next deadline; a wake before the deadline changes nothing.
    pub fn repeat(&mut self, now: Instant) -> Transition {
        let Some(deadline) = self.deadline else {
            return Transition::Unchanged;
        };
        if now < deadline {
            return Transition::Unchanged;
        }
        let Some(hold) = self.hold else {
            self.deadline = None;
            return Transition::Released;
        };
        // Keep the cadence when on time; a late wake skips the missed slots instead of
        // catching up with a burst.
        let next = deadline
            .checked_add(REPEAT)
            .filter(|next| *next > now)
            .or_else(|| now.checked_add(REPEAT))
            .unwrap_or(deadline);
        self.deadline = Some(next);
        Transition::Move {
            direction: hold.direction,
            deadline: next,
        }
    }

    /// Forgets everything: no device, no hold, no deadline. Reports whether a hold ended.
    pub fn reset(&mut self) -> Transition {
        let transition = self.release();
        self.tracked = None;
        self.stick = Stick::default();
        self.dpad = DpadHeld::default();
        transition
    }

    /// Starts tracking `device` with its stick at `stick`, unless it is already tracked.
    fn take_over(&mut self, device: GamepadDeviceId, stick: Stick) {
        if self.tracked == Some(device) {
            return;
        }
        self.tracked = Some(device);
        self.stick = stick;
        self.dpad = DpadHeld::default();
    }

    fn engage(&mut self, hold: Hold, now: Instant) -> Transition {
        self.hold = Some(hold);
        let deadline = now.checked_add(INITIAL_REPEAT).unwrap_or(now);
        self.deadline = Some(deadline);
        Transition::Move {
            direction: hold.direction,
            deadline,
        }
    }

    fn release(&mut self) -> Transition {
        if self.hold.take().is_none() {
            return Transition::Unchanged;
        }
        self.deadline = None;
        Transition::Released
    }
}

/// The stick's direction given `current`, a stick hold or none (see the module docs).
fn stick_direction(stick: Stick, current: Option<Dir>) -> Option<Dir> {
    let (dominant, magnitude) = stick.dominant();
    let start = |direction: Dir, magnitude: f32| (magnitude >= ACTIVATE).then_some(direction);
    match current {
        Some(held) => {
            let along = stick.along(held);
            if along < RELEASE {
                // Let go or reversed: a new direction may start from this same event.
                return start(dominant, magnitude);
            }
            // The other axis takes over only when fully engaged and dominant by the
            // hysteresis width, so a held diagonal does not flip-flop.
            if dominant != held && magnitude >= ACTIVATE && magnitude >= along + HYSTERESIS {
                return Some(dominant);
            }
            Some(held)
        }
        None => start(dominant, magnitude),
    }
}
