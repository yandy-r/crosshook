//! Linux gamepad I/O. A single reader owns gilrs and waits on its device descriptor
//! and a focus-rescan socket. Both are event sources; neither uses an idle timer.

mod reader;
pub use reader::{start, ReaderControl};

use std::fmt;
use std::time::{Duration, Instant};

use gilrs::{Axis, Button, Error, EventType};

use crate::input::gamepad::devices::Device;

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

/// Numeric identity of one device, as gilrs numbers it. Runtime-only; never persisted
/// or logged with a device path.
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
#[derive(Debug, Clone, PartialEq)]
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
    Devices(Vec<(GamepadDeviceId, Device)>),
    Resumed,
    /// The reader could not start or stopped; it will send nothing else.
    Unavailable,
}

/// The event time is captured on the reader, before bounded-channel backpressure.
pub struct TimedEvent {
    pub event: PadEvent,
    pub at: Instant,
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
        // The reader handles Connected separately by refreshing inventory. The enum is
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
/// The reader blocks while neutral, but a wake that yields nothing (a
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

thread_local! {
    static INVENTORY: std::cell::RefCell<Vec<crosshook_core::export::diagnostics::GamepadDiagnostic>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

pub(crate) fn record_inventory(devices: impl Iterator<Item = (Device, bool, bool)>) {
    use crate::input::gamepad::devices::DeviceClass;
    use crosshook_core::export::diagnostics::{GamepadClass, GamepadDiagnostic};

    let mut devices: Vec<_> = devices
        .map(|(device, active, suppressed)| {
            let class = match device.class {
                DeviceClass::SteamVirtual => GamepadClass::SteamVirtual,
                DeviceClass::SteamDeckBuiltin => GamepadClass::SteamDeckBuiltin,
                DeviceClass::ExternalPhysical => GamepadClass::ExternalPhysical,
                DeviceClass::Unknown => GamepadClass::Unknown,
            };
            GamepadDiagnostic::new(class, device.vendor, device.product, active, suppressed)
        })
        .collect();
    devices.sort_by(|a, b| {
        a.vendor_product
            .cmp(&b.vendor_product)
            .then(b.active.cmp(&a.active))
    });
    INVENTORY.set(devices);
}

pub(super) fn diagnostic_attachment(
) -> Result<crosshook_app::services::DiagnosticAttachment, serde_json::Error> {
    use crosshook_core::export::diagnostics::gamepads_json;
    Ok(crosshook_app::services::DiagnosticAttachment {
        name: "gamepads.json".to_owned(),
        contents: INVENTORY.with_borrow(|devices| gamepads_json(devices))?,
    })
}
