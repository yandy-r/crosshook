//! The gamepad reader: the one thread that owns gilrs and turns its events into owned
//! [`PadEvent`]s for the UI.
//!
//! `bridge/` is the only place blocking I/O runs (AGENTS.md § Native UI rules), so the gilrs
//! context lives here, on a process-lifetime thread named [`READER_THREAD`], and nowhere else.
//! [`start`] spawns that thread and returns the receiving end of a bounded channel;
//! `crate::input::gamepad` turns the events into navigation intents on the gpui side.
//!
//! # Lifecycle
//!
//! - The thread builds gilrs with the default mappings and filters (so the embedded database
//!   and `SDL_GAMECONTROLLERCONFIG` still apply) and only force feedback disabled, then blocks
//!   in `next_event_blocking(None)` while nothing happens: no polling, no timeout, no idle
//!   wake-up.
//! - Every supported button and left-stick axis becomes a fixed owned [`PadEvent`], tagged
//!   with the numeric [`GamepadDeviceId`] (the seam a later device policy can build on).
//!   Everything else is dropped: the right stick, `ButtonChanged`, `ButtonRepeated`, unknown
//!   and future variants. `Connected` does nothing.
//! - The channel holds [`CHANNEL_CAPACITY`] entries. A full channel blocks the reader
//!   (`blocking_send`) instead of dropping, so a release always follows its press.
//! - Nothing joins the thread: gilrs has no public wake or join counterpart. When the UI drops
//!   the receiver the next send fails and the thread exits; an idle reader lives until the
//!   process exits.
//! - Failures are terminal and silent. A reader that cannot start, or that keeps waking with
//!   no event at all (a spin, see `EmptyReadBurst`), sends [`PadEvent::Unavailable`] once and
//!   exits. No retry, no dialog: keyboard navigation simply stays the only input.
//!
//! Tests drive [`normalize`] with synthetic `EventType`s and numeric ids. A full gilrs
//! `Event` cannot be built safely from outside the crate, and no test starts gilrs.

use std::fmt;
use std::thread;
use std::time::{Duration, Instant};

use gilrs::{Axis, Button, Error, EventType, GilrsBuilder};
use tokio::sync::mpsc;

/// Name of the reader thread.
pub const READER_THREAD: &str = "crosshook-gamepad";

/// Entries between the reader and the UI. Bounds queued work and memory; the reader blocks
/// on a full channel rather than dropping a release.
pub const CHANNEL_CAPACITY: usize = 64;

/// Consecutive immediate empty reads after which the reader gives up (see `EmptyReadBurst`).
const EMPTY_READ_BURST: u32 = 256;

/// A read that returns within this counts as immediate: a blocking read that was woken but
/// produced nothing.
const IMMEDIATE: Duration = Duration::from_millis(1);

/// Numeric identity of one device, as gilrs numbers it. Runtime-only; an opaque seam for a
/// later device policy (YAN-845), never persisted or logged with a device path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GamepadDeviceId(pub u64);

impl From<usize> for GamepadDeviceId {
    fn from(id: usize) -> Self {
        Self(u64::try_from(id).unwrap_or(u64::MAX))
    }
}

/// A button the shell navigates with. The names follow gilrs: `LeftTrigger`/`RightTrigger`
/// are the bumpers (LB/RB) and `LeftTrigger2`/`RightTrigger2` the analog triggers (LT/RT).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PadControl {
    South,
    East,
    North,
    LeftTrigger,
    RightTrigger,
    LeftTrigger2,
    RightTrigger2,
    DPadUp,
    DPadDown,
    DPadLeft,
    DPadRight,
}

impl PadControl {
    /// The supported gilrs buttons, one per variant, in declaration order.
    pub const ALL: [Self; 11] = [
        Self::South,
        Self::East,
        Self::North,
        Self::LeftTrigger,
        Self::RightTrigger,
        Self::LeftTrigger2,
        Self::RightTrigger2,
        Self::DPadUp,
        Self::DPadDown,
        Self::DPadLeft,
        Self::DPadRight,
    ];

    fn from_button(button: Button) -> Option<Self> {
        match button {
            Button::South => Some(Self::South),
            Button::East => Some(Self::East),
            Button::North => Some(Self::North),
            Button::LeftTrigger => Some(Self::LeftTrigger),
            Button::RightTrigger => Some(Self::RightTrigger),
            Button::LeftTrigger2 => Some(Self::LeftTrigger2),
            Button::RightTrigger2 => Some(Self::RightTrigger2),
            Button::DPadUp => Some(Self::DPadUp),
            Button::DPadDown => Some(Self::DPadDown),
            Button::DPadLeft => Some(Self::DPadLeft),
            Button::DPadRight => Some(Self::DPadRight),
            _ => None,
        }
    }
}

/// The axes the shell navigates with: the left stick only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PadAxis {
    LeftStickX,
    LeftStickY,
}

impl PadAxis {
    fn from_axis(axis: Axis) -> Option<Self> {
        match axis {
            Axis::LeftStickX => Some(Self::LeftStickX),
            Axis::LeftStickY => Some(Self::LeftStickY),
            _ => None,
        }
    }
}

/// One normalized device event, owned and `Send`: the only thing that crosses from the
/// reader thread to the UI.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PadEvent {
    ButtonPressed {
        device: GamepadDeviceId,
        button: PadControl,
    },
    ButtonReleased {
        device: GamepadDeviceId,
        button: PadControl,
    },
    /// `value` is sanitized: neutral when not finite, else clamped to `[-1.0, 1.0]`.
    AxisChanged {
        device: GamepadDeviceId,
        axis: PadAxis,
        value: f32,
    },
    Disconnected {
        device: GamepadDeviceId,
    },
    /// The reader could not start or stopped; it will send nothing else.
    Unavailable,
}

/// Neutral for a value that is not finite, clamped to `[-1.0, 1.0]` otherwise.
pub fn axis_value(raw: f32) -> f32 {
    if raw.is_finite() {
        raw.clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

/// Normalizes one gilrs event of device `device` into an owned event, or `None` when the
/// event carries nothing the shell acts on. Pure: the time stamp and the platform code are
/// dropped here, and the gilrs enums never leave this crate.
pub fn normalize(device: GamepadDeviceId, event: &EventType) -> Option<PadEvent> {
    match *event {
        EventType::ButtonPressed(button, _) => {
            PadControl::from_button(button).map(|button| PadEvent::ButtonPressed { device, button })
        }
        EventType::ButtonReleased(button, _) => PadControl::from_button(button)
            .map(|button| PadEvent::ButtonReleased { device, button }),
        EventType::AxisChanged(axis, value, _) => {
            PadAxis::from_axis(axis).map(|axis| PadEvent::AxisChanged {
                device,
                axis,
                value: axis_value(value),
            })
        }
        EventType::Disconnected => Some(PadEvent::Disconnected { device }),
        // Edges only: a changed value repeats what the press or release already said.
        // Connected changes nothing until the device produces input. The enum is
        // non-exhaustive: unknown and future variants land here too.
        EventType::Connected
        | EventType::ButtonChanged(..)
        | EventType::ButtonRepeated(..)
        | EventType::Dropped
        | EventType::ForceFeedbackEffectCompleted
        | _ => None,
    }
}

/// The reader thread could not be spawned. The message is fixed text; the cause is kept
/// for the error chain only.
#[derive(Debug)]
pub struct SpawnError {
    source: std::io::Error,
}

impl fmt::Display for SpawnError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the gamepad reader could not be started")
    }
}

impl std::error::Error for SpawnError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.source)
    }
}

impl From<std::io::Error> for SpawnError {
    fn from(source: std::io::Error) -> Self {
        Self { source }
    }
}

/// Starts the reader thread and returns the receiving end. Only the spawn can fail here; a
/// gilrs that cannot start reports [`PadEvent::Unavailable`] through the channel instead.
pub fn start() -> Result<mpsc::Receiver<PadEvent>, SpawnError> {
    let (tx, rx) = mpsc::channel(CHANNEL_CAPACITY);
    thread::Builder::new()
        .name(READER_THREAD.to_owned())
        .spawn(move || read(tx))?;
    Ok(rx)
}

/// The reader's whole life: build gilrs, then forward normalized events until the UI stops
/// listening. Runs on the reader thread with nothing from gpui in scope.
fn read(tx: mpsc::Sender<PadEvent>) {
    let mut gilrs = match GilrsBuilder::new().with_force_feedback(false).build() {
        Ok(gilrs) => gilrs,
        Err(error) => {
            tracing::warn!(
                category = start_failure(&error),
                "gamepad input unavailable: the device reader could not start"
            );
            let _ = tx.blocking_send(PadEvent::Unavailable);
            return;
        }
    };
    let mut burst = EmptyReadBurst::default();
    loop {
        let started = Instant::now();
        let Some(event) = gilrs.next_event_blocking(None) else {
            if burst.push(started.elapsed()) {
                tracing::warn!(
                    "gamepad input stopped: the device reader kept waking with no event"
                );
                let _ = tx.blocking_send(PadEvent::Unavailable);
                return;
            }
            continue;
        };
        burst.reset();
        let device = GamepadDeviceId::from(usize::from(event.id));
        if let Some(pad) = normalize(device, &event.event) {
            // The UI dropped the receiver: nothing listens any more.
            if tx.blocking_send(pad).is_err() {
                return;
            }
        }
    }
}

/// The fixed category of a reader that could not start, for the log only. The error itself is
/// never formatted: its text may carry a device path, an OS error or mapping details. The
/// enum is non-exhaustive, so a variant added later gets the last line instead of a leak.
fn start_failure(error: &Error) -> &'static str {
    match error {
        Error::NotImplemented(_) => "unsupported platform",
        Error::InvalidAxisToBtn => "invalid axis-button configuration",
        Error::Other(_) => "device backend unavailable",
        _ => "unrecognized error",
    }
}

/// Bounds how often a blocking read may come back empty at once.
///
/// `next_event_blocking(None)` blocks while neutral, but a wake that yields nothing (a
/// hotplug notice for a device gilrs does not report, or a failing poll) returns `None`
/// right away. One such read is normal and the next one blocks again. Only a run of
/// immediate empty reads is a spin, and that is bounded: past [`EMPTY_READ_BURST`] the
/// reader reports [`PadEvent::Unavailable`] and exits instead of busy-looping.
#[derive(Debug, Default)]
struct EmptyReadBurst {
    consecutive: u32,
}

impl EmptyReadBurst {
    /// Records an empty read that took `elapsed`. Returns `true` once the run is a spin.
    fn push(&mut self, elapsed: Duration) -> bool {
        if elapsed >= IMMEDIATE {
            self.consecutive = 0;
            return false;
        }
        self.consecutive = self.consecutive.saturating_add(1);
        self.consecutive >= EMPTY_READ_BURST
    }

    fn reset(&mut self) {
        self.consecutive = 0;
    }
}

#[cfg(test)]
mod tests;
